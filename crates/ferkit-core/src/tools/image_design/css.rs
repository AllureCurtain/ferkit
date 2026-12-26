use super::design::{color, invalid, png};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
use image::{imageops, GrayImage, Luma, Pixel, Rgba, RgbaImage};
use serde::Deserialize;
use serde_json::{json, Value};

pub(super) fn preview(text: String, mut data: Value, img: &RgbaImage) -> ToolResult<ToolOutput> {
    data["css"] = json!(text);
    let mut result = ToolOutput::with_structured(text, data);
    result.preview_png = Some(png(img)?);
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    color: String,
    position: f64,
}
fn mix(a: Rgba<u8>, b: Rgba<u8>, t: f64) -> Rgba<u8> {
    let left = (1. - t) * a[3] as f64;
    let right = t * b[3] as f64;
    let alpha = left + right;
    let mut p = Rgba([0, 0, 0, alpha.round() as u8]);
    if alpha > 0. {
        for i in 0..3 {
            p[i] = ((a[i] as f64 * left + b[i] as f64 * right) / alpha).round() as u8;
        }
    }
    p
}
pub(super) fn gradient(
    raw: &str,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let stops: Vec<Stop> = serde_json::from_str(raw).map_err(invalid)?;
    if !(2..=256).contains(&stops.len()) {
        return Err(invalid("Expected 2 to 256 color stops"));
    }
    let mut positions = Vec::new();
    let mut labels = Vec::new();
    let mut previous = 0.;
    for stop in stops {
        if !(previous..=100.).contains(&stop.position) {
            return Err(invalid(
                "Positions must be nondecreasing percentages between 0 and 100",
            ));
        }
        previous = stop.position;
        positions.push((stop.position, color(&stop.color)?));
        labels.push(format!("{} {}%", stop.color, stop.position));
    }
    let kind = o.get_str("gradient_type", "linear");
    let angle = o.get_i64("angle", 90);
    let geometry = match kind {
        "radial" => "circle".to_owned(),
        "conic" => format!("from {angle}deg"),
        _ => format!("{angle}deg"),
    };
    let css = format!(
        "background: {kind}-gradient({geometry}, {});",
        labels.join(", ")
    );
    let (sin, cos) = (angle as f64).to_radians().sin_cos();
    let mut img = RgbaImage::new(480, 240);
    for (x, y, p) in img.enumerate_pixels_mut() {
        if x == 0 {
            cancel.check()?;
        }
        let (x, y) = (x as f64 - 239.5, y as f64 - 119.5);
        let pos = 100.
            * match kind {
                "radial" => x.hypot(y) / 240f64.hypot(120.),
                "conic" => (x.atan2(-y).to_degrees() - angle as f64).rem_euclid(360.) / 360.,
                _ => 0.5 + (x * sin - y * cos) / (480. * sin.abs() + 240. * cos.abs()),
            };
        let i = positions.partition_point(|(k, _)| *k <= pos);
        *p = if i == 0 {
            positions[0].1
        } else if i == positions.len() {
            positions[i - 1].1
        } else {
            let (a, start) = positions[i - 1];
            let (b, end) = positions[i];
            mix(start, end, (pos - a) / (b - a))
        };
    }
    preview(css, json!({"type":kind,"stops":labels}), &img)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    x: i32,
    y: i32,
    color: String,
    #[serde(default)]
    blur: u32,
    #[serde(default)]
    spread: i32,
    #[serde(default)]
    inset: bool,
}
fn inside(x: i32, y: i32, d: i32) -> bool {
    (120 - d..360 + d).contains(&x) && (64 - d..176 + d).contains(&y)
}
pub(super) fn shadow(raw: &str, cancel: &CancellationToken) -> ToolResult<ToolOutput> {
    let layers: Vec<Layer> = serde_json::from_str(raw).map_err(invalid)?;
    if !(1..=16).contains(&layers.len()) {
        return Err(invalid("Expected 1 to 16 shadow layers"));
    }
    let mut labels = Vec::new();
    let mut img = RgbaImage::from_fn(480, 240, |x, y| {
        if inside(x as i32, y as i32, 0) {
            Rgba([255, 255, 255, 255])
        } else {
            Rgba([232, 235, 240, 255])
        }
    });
    for l in &layers {
        if l.x.unsigned_abs() > 4096
            || l.y.unsigned_abs() > 4096
            || l.spread.unsigned_abs() > 4096
            || l.blur > 512
        {
            return Err(invalid("Shadow offsets or blur too large"));
        }
        let prefix = if l.inset { "inset " } else { "" };
        labels.push(format!(
            "{prefix}{}px {}px {}px {}px {}",
            l.x, l.y, l.blur, l.spread, l.color
        ));
    }
    // CSS paints the first layer closest to the viewer.
    for layer in layers.iter().rev() {
        cancel.check()?;
        let ink = color(&layer.color)?;
        let spread = if layer.inset {
            -layer.spread
        } else {
            layer.spread
        };
        let mut mask = GrayImage::from_fn(480, 240, |x, y| {
            let filled = inside(x as i32 - layer.x, y as i32 - layer.y, spread) != layer.inset;
            Luma([if filled { ink[3] } else { 0 }])
        });
        if layer.blur > 0 {
            mask = imageops::fast_blur(&mask, layer.blur as f32 / 2.);
        }
        for (x, y, p) in img.enumerate_pixels_mut() {
            if inside(x as i32, y as i32, 0) == layer.inset {
                let mut c = ink;
                c[3] = mask[(x, y)][0];
                p.blend(&c);
            }
        }
    }
    preview(
        format!("box-shadow: {};", labels.join(",\n  ")),
        json!({"layers":labels}),
        &img,
    )
}
