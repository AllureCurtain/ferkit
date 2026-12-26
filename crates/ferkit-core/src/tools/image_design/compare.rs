//! Pixelmatch OKLab HyAB and antialiasing rules. See THIRD_PARTY_NOTICES.md.
use super::design::{color, edited, invalid};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
use image::{Rgba, RgbaImage};
use serde_json::json;
use std::sync::LazyLock;

type Pixel = Rgba<u8>;
type Point = (u32, u32);

static LINEAR: LazyLock<[f64; 257]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let c = i.min(255) as f64 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
});
static ROOTS: LazyLock<[f64; 4098]> =
    LazyLock::new(|| std::array::from_fn(|i| (i as f64 / 4096.).cbrt()));
fn root(v: f64) -> f64 {
    let t = v * 4096.;
    let i = t as usize;
    if i < 8 {
        v.cbrt()
    } else {
        ROOTS[i] + (ROOTS[i + 1] - ROOTS[i]) * t.fract()
    }
}
fn lab(p: Pixel, bg: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = std::array::from_fn(|i| {
        let c = bg[i] + (p[i] as f64 - bg[i]) * p[3] as f64 / 255.;
        let j = c as usize;
        LINEAR[j] + (LINEAR[j + 1] - LINEAR[j]) * c.fract()
    });
    let l = root(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    let m = root(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    let s = root(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    let lightness = (1.206 / 1.03) * (0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s);
    let x = lightness - 0.206;
    [
        0.5 * (x + (x * x + 0.12 * lightness).sqrt()),
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
    ]
}
fn luma(p: Pixel) -> f64 {
    p[0] as f64 * 0.29889531 + p[1] as f64 * 0.58662247 + p[2] as f64 * 0.11448223
}
fn neighbors(img: &RgbaImage, (x, y): Point) -> impl Iterator<Item = Point> {
    let ys = y.saturating_sub(1)..=(y + 1).min(img.height() - 1);
    (x.saturating_sub(1)..=(x + 1).min(img.width() - 1))
        .flat_map(move |i| ys.clone().map(move |j| (i, j)))
        .filter(move |p| *p != (x, y))
}
fn edge(img: &RgbaImage, (x, y): Point) -> bool {
    x == 0 || y == 0 || x + 1 == img.width() || y + 1 == img.height()
}
fn solid(img: &RgbaImage, pos: Point) -> bool {
    neighbors(img, pos).filter(|p| img[*p] == img[pos]).count() + usize::from(edge(img, pos)) > 2
}
fn antialiased(img: &RgbaImage, other: &RgbaImage, pos: Point) -> bool {
    let mut same = usize::from(edge(img, pos));
    let mut min = (0., pos);
    let mut max = min;
    let center = img[pos];
    for p in neighbors(img, pos) {
        let n = img[p];
        let mut delta =
            ((luma(center) - 255.) * center[3] as f64 - (luma(n) - 255.) * n[3] as f64) / 255.;
        if delta == 0. {
            delta = (center[3] as f64 - n[3] as f64) / 2.;
        }
        if delta == 0. {
            same += 1;
            if same > 2 {
                return false;
            }
        } else if delta < min.0 {
            min = (delta, p);
        } else if delta > max.0 {
            max = (delta, p);
        }
    }
    min.0 < 0.
        && max.0 > 0.
        && [min.1, max.1]
            .into_iter()
            .any(|p| solid(img, p) && solid(other, p))
}

pub(super) fn diff(
    a: &RgbaImage,
    b: &RgbaImage,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let (w, h) = a.dimensions();
    if (w, h) != b.dimensions() {
        return Err(invalid("Image dimensions must match"));
    }
    let threshold = o.get_i64("threshold", 10) as f64 / 100.;
    let alpha = o.get_i64("alpha", 10) as f64 / 100.;
    let mask = o.get_bool("diff_mask", false);
    let checker = o.get_bool("checkerboard", true);
    let include_aa = o.get_bool("include_aa", false);
    let highlight = color(o.get_str("diff_color", "#ff0000"))?;
    let alt = match o.get_str("diff_color_alt", "") {
        "" => highlight,
        s => color(s)?,
    };
    let mut out = RgbaImage::new(w, h);
    let mut count = 0;
    let mut excluded = 0;
    let mut bounds = [w, h, 0, 0];
    for (x, y, dest) in out.enumerate_pixels_mut() {
        if x == 0 {
            cancel.check()?;
        }
        let pos = (x, y);
        let (p, q) = (a[pos], b[pos]);
        if p != q {
            let hash = (y * w + x).wrapping_mul(0x9e3779b1);
            let bg = if checker {
                std::array::from_fn(|i| 48. + 159. * ((hash >> (31 - i)) & 1) as f64)
            } else {
                [255.; 3]
            };
            let [l, u, v] = lab(p, bg);
            let [l2, u2, v2] = lab(q, bg);
            if (l - l2).abs() + (u - u2).hypot(v - v2) > threshold {
                if !include_aa && (antialiased(a, b, pos) || antialiased(b, a, pos)) {
                    excluded += 1;
                    if !mask {
                        *dest = Rgba([255, 255, 0, 255]);
                    }
                } else {
                    count += 1;
                    *dest = if l > l2 { alt } else { highlight };
                    bounds = [
                        bounds[0].min(x),
                        bounds[1].min(y),
                        bounds[2].max(x),
                        bounds[3].max(y),
                    ];
                }
                continue;
            }
        }
        if !mask {
            let g = (255. + (luma(p) - 255.) * alpha * p[3] as f64 / 255.) as u8;
            *dest = Rgba([g, g, g, 255]);
        }
    }
    edited(
        &out,
        json!({"different_pixels":count,"total_pixels":w*h,"difference_ratio":count as f64/(w*h) as f64,"antialiased_pixels":excluded,"bounds":(count>0).then_some(bounds)}),
    )
}
