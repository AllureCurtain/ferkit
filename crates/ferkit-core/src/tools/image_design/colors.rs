use super::css;
use super::design::{edited, invalid};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};
use image::{Rgba, RgbaImage};
use serde_json::json;

// Brettel 1997 transforms from DevToys.Tools. See THIRD_PARTY_NOTICES.md.
pub(super) fn simulate(
    mut img: RgbaImage,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let kind = o.get_str("vision", "protanopia");
    let (normal, planes): ([f32; 3], [[f32; 9]; 2]) = match kind {
        "protanopia" => (
            [0.00048, 0.00393, -0.00441],
            [
                [
                    0.14980, 1.19548, -0.34528, 0.10764, 0.84864, 0.04372, 0.00384, -0.00540,
                    1.00156,
                ],
                [
                    0.14570, 1.16172, -0.30742, 0.10816, 0.85291, 0.03892, 0.00386, -0.00524,
                    1.00139,
                ],
            ],
        ),
        "deuteranopia" => (
            [-0.00281, -0.00611, 0.00892],
            [
                [
                    0.36477, 0.86381, -0.22858, 0.26294, 0.64245, 0.09462, -0.02006, 0.02728,
                    0.99278,
                ],
                [
                    0.37298, 0.88166, -0.25464, 0.25954, 0.63506, 0.10540, -0.01980, 0.02784,
                    0.99196,
                ],
            ],
        ),
        "tritanopia" => (
            [0.03901, -0.02788, -0.01113],
            [
                [
                    1.01277, 0.13548, -0.14826, -0.01243, 0.86812, 0.14431, 0.07589, 0.80500,
                    0.11911,
                ],
                [
                    0.93678, 0.18979, -0.12657, 0.06154, 0.81526, 0.12320, -0.37562, 1.12767,
                    0.24796,
                ],
            ],
        ),
        _ => return Err(invalid("Unknown color vision deficiency")),
    };
    let strength = o.get_i64("strength", 100) as f32 / 100.;
    let table: [f32; 256] = std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        if x < 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    });
    if strength > 0. {
        for row in img.rows_mut() {
            cancel.check()?;
            for p in row {
                let rgb = [
                    table[p[0] as usize],
                    table[p[1] as usize],
                    table[p[2] as usize],
                ];
                let dot = |v: &[f32]| rgb[0] * v[0] + rgb[1] * v[1] + rgb[2] * v[2];
                let plane = &planes[usize::from(dot(&normal) < 0.)];
                for (i, coefficients) in plane.as_chunks::<3>().0.iter().enumerate() {
                    let c = (dot(coefficients) * strength + rgb[i] * (1. - strength)).clamp(0., 1.);
                    p[i] = if c < 0.0031308 {
                        (0.5 + 12.92 * c * 255.) as u8
                    } else if c >= 1. {
                        255
                    } else {
                        (255. * (c.powf(1. / 2.4) * 1.055 - 0.055)) as u8
                    };
                }
            }
        }
    }
    edited(&img, json!({"vision":kind,"strength":strength}))
}

// Accumulate channel sums in a bounded 5-bit histogram, then split the most
// populated color ranges at their weighted median.
#[derive(Clone, Copy, Default)]
struct Bin {
    sums: [u64; 3],
    count: u64,
}
impl Bin {
    fn rgb(&self) -> [u8; 3] {
        self.sums.map(|c| ((c + self.count / 2) / self.count) as u8)
    }
}
fn split_axis(bins: &[Bin]) -> (u64, usize) {
    let mut lo = [255u8; 3];
    let mut hi = [0u8; 3];
    let mut count = 0;
    for bin in bins {
        count += bin.count;
        for (i, c) in bin.rgb().into_iter().enumerate() {
            lo[i] = lo[i].min(c);
            hi[i] = hi[i].max(c);
        }
    }
    (0..3)
        .map(|i| (u64::from(hi[i] - lo[i]) * count, i))
        .max()
        .unwrap_or_default()
}
pub(super) fn palette(
    img: &RgbaImage,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let mut hist = vec![Bin::default(); 32768];
    let mut total = 0u64;
    for row in img.rows() {
        cancel.check()?;
        for p in row.filter(|p| p[3] != 0) {
            let key = p.0[..3]
                .iter()
                .fold(0usize, |k, c| (k << 5) + usize::from(c >> 3));
            let bin = &mut hist[key];
            bin.count += 1;
            total += 1;
            for (i, sum) in bin.sums.iter_mut().enumerate() {
                *sum += u64::from(p[i]);
            }
        }
    }
    if total == 0 {
        return Err(invalid("Image has no visible pixels"));
    }
    hist.retain(|bin| bin.count > 0);
    let mut groups = vec![hist];
    while groups.len() < o.get_i64("colors", 6).clamp(1, 32) as usize {
        cancel.check()?;
        let Some((_, axis, index)) = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.len() > 1)
            .map(|(i, g)| {
                let (score, axis) = split_axis(g);
                (score, axis, i)
            })
            .max()
        else {
            break;
        };
        let group = &mut groups[index];
        group.sort_by_key(|b| b.rgb()[axis]);
        let half = group.iter().map(|b| b.count).sum::<u64>().div_ceil(2);
        let mut n = 0;
        let mut split = 0;
        while n < half && split < group.len() - 1 {
            n += group[split].count;
            split += 1;
        }
        let tail = group.split_off(split);
        groups.push(tail);
    }
    let mut swatches: Vec<Bin> = groups
        .into_iter()
        .map(|group| {
            group.into_iter().fold(Bin::default(), |mut sum, bin| {
                sum.count += bin.count;
                for i in 0..3 {
                    sum.sums[i] += bin.sums[i];
                }
                sum
            })
        })
        .collect();
    swatches.sort_by_key(|b| (std::cmp::Reverse(b.count), b.rgb()));
    let mut text = String::from(":root {\n");
    let mut colors = Vec::new();
    let mut preview = RgbaImage::new(480, 160);
    let mut offset = 0;
    for (i, bin) in swatches.iter().enumerate() {
        let [r, g, b] = bin.rgb();
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        text.push_str(&format!("  --color-{}: {hex};\n", i + 1));
        colors.push(json!({"hex":hex,"rgb":[r,g,b],"count":bin.count,"ratio":bin.count as f64/total as f64}));
        for x in offset * 480 / total..(offset + bin.count) * 480 / total {
            for y in 0..160 {
                preview.put_pixel(x as u32, y, Rgba([r, g, b, 255]));
            }
        }
        offset += bin.count;
    }
    text.push('}');
    css::preview(
        text,
        json!({"colors":colors,"visible_pixels":total}),
        &preview,
    )
}
