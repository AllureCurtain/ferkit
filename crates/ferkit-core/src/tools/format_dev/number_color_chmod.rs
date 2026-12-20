//! Number Base Converter (`number-base`), CSS Color & WCAG 2.1 Contrast (`color-convert`),
//! and Unix `chmod` Permission Calculator (`chmod-calc`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

// ---------------------------------------------------------------------------
// 1. Number Base / Radix Converter (`number-base`)
// ---------------------------------------------------------------------------

/// Converts 128-bit integers across Binary (`0b`), Octal (`0o`), Decimal, and Hexadecimal (`0x`).
pub struct NumberBaseTool;

impl Tool for NumberBaseTool {
    fn id(&self) -> &'static str {
        "number-base"
    }

    fn name(&self) -> &'static str {
        "Number Base (Radix) Converter"
    }

    fn summary(&self) -> &'static str {
        "Convert 128-bit integers across Binary (0b), Octal (0o), Decimal, and Hexadecimal (0x)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["radix", "base"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "binary", "octal", "decimal", "hex", "radix", "base", "integer",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "from_base",
            "Input Base",
            "`auto` detects `0x`, `0b`, `0o` prefixes or defaults to decimal",
            vec!["auto", "10", "16", "2", "8"],
            "auto",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("0xFF_00_AA"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let clean: String = input
            .try_borrow_text()?
            .trim()
            .chars()
            .filter(|&c| c != '_')
            .collect();
        if clean.is_empty() {
            return Err(ToolError::InvalidInput(
                "expected an integer (e.g. `255`, `0xFF`, `0b11111111`, `0o377`)".to_owned(),
            ));
        }

        let from = options.get_str("from_base", "auto");
        // Only strip a prefix when `from_base == "auto"` OR the prefix matches the requested base
        // (so e.g. `0b12` with `from_base=16` parses as 0x0B12 = 2834 instead of stripping `0b`!).
        let (radix, digits): (u32, &str) = match from {
            "auto" => {
                if let Some(rest) = clean
                    .strip_prefix("0x")
                    .or_else(|| clean.strip_prefix("0X"))
                {
                    (16, rest)
                } else if let Some(rest) = clean
                    .strip_prefix("0b")
                    .or_else(|| clean.strip_prefix("0B"))
                {
                    (2, rest)
                } else if let Some(rest) = clean
                    .strip_prefix("0o")
                    .or_else(|| clean.strip_prefix("0O"))
                {
                    (8, rest)
                } else {
                    (10, clean.as_str())
                }
            }
            "16" => (
                16,
                clean
                    .strip_prefix("0x")
                    .or_else(|| clean.strip_prefix("0X"))
                    .unwrap_or(clean.as_str()),
            ),
            "2" => (
                2,
                clean
                    .strip_prefix("0b")
                    .or_else(|| clean.strip_prefix("0B"))
                    .unwrap_or(clean.as_str()),
            ),
            "8" => (
                8,
                clean
                    .strip_prefix("0o")
                    .or_else(|| clean.strip_prefix("0O"))
                    .unwrap_or(clean.as_str()),
            ),
            "10" => (10, clean.as_str()),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "from_base".to_owned(),
                    reason: format!("unsupported base `{other}` (expected auto, 2, 8, 10, or 16)"),
                });
            }
        };

        let val = u128::from_str_radix(digits, radix).map_err(|e| {
            ToolError::InvalidInput(format!("invalid base-{radix} integer `{clean}`: {e}"))
        })?;

        let structured = json!({
            "decimal": val.to_string(),
            "hex_lower": format!("0x{val:x}"),
            "hex_upper": format!("0x{val:X}"),
            "octal": format!("0o{val:o}"),
            "binary": format!("0b{val:b}"),
            "bit_length": 128 - val.leading_zeros(),
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

// ---------------------------------------------------------------------------
// 2. CSS Color & WCAG 2.1 Contrast (`color-convert`)
// ---------------------------------------------------------------------------

/// Converts CSS colors across `#HEX`, `rgb()`, `hsl()`, and normalized `[0..1]` floats + WCAG 2.1 luminance.
pub struct ColorConvertTool;

impl Tool for ColorConvertTool {
    fn id(&self) -> &'static str {
        "color-convert"
    }

    fn name(&self) -> &'static str {
        "CSS Color & WCAG Contrast"
    }

    fn summary(&self) -> &'static str {
        "Convert CSS #HEX, rgb(), hsl(), OKLCH, and CMYK colors with Tailwind 50-950 scale & WCAG 2.1 contrast"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["color", "rgb", "hsl", "oklch", "cmyk"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "color", "hex", "rgb", "rgba", "hsl", "hsla", "oklch", "cmyk", "tailwind", "palette",
            "wcag", "contrast", "css",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::text_opt(
            "compare_with",
            "Compare With Color (WCAG)",
            "Optional second CSS color (e.g. #FFFFFF or #0F172A) to test exact WCAG 2.1 AA/AAA contrast",
            "",
        )]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if let Some(hex) = s.strip_prefix('#') {
            if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Confidence::new(0.89);
            }
        }
        let low = s.to_ascii_lowercase();
        if (low.starts_with("rgb(")
            || low.starts_with("rgba(")
            || low.starts_with("hsl(")
            || low.starts_with("hsla("))
            && low.ends_with(')')
        {
            return Confidence::new(0.89);
        }
        Confidence::NONE
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn preview_kind(&self, _options: &ToolOptions) -> PreviewKind {
        PreviewKind::Color
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("#3B82F6"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let (r, g, b, a) = parse_css_color(raw.trim())?;
        let (h, s, l) = rgb_to_hsl(r, g, b);
        let (ok_l, ok_c, ok_h) = rgb_to_oklch(r, g, b);
        let (cmyk_c, cmyk_m, cmyk_y, cmyk_k) = rgb_to_cmyk(r, g, b);
        let lum = relative_luminance(r, g, b);
        let contrast_white = 1.05 / (lum + 0.05);
        let contrast_black = (lum + 0.05) / 0.05;

        let hex = if (a - 1.0).abs() < 1e-4 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{:02X}", (a * 255.0).round() as u8)
        };

        let tailwind_scale = build_tailwind_scale(h, s, l);

        let compare_raw = options.get_str("compare_with", "").trim();
        let wcag_pair = if !compare_raw.is_empty() {
            let (r2, g2, b2, _) = parse_css_color(compare_raw)?;
            let lum2 = relative_luminance(r2, g2, b2);
            let ratio = (lum.max(lum2) + 0.05) / (lum.min(lum2) + 0.05);
            let rounded = (ratio * 100.0).round() / 100.0;
            Some(json!({
                "against": format!("#{r2:02X}{g2:02X}{b2:02X}"),
                "contrast_ratio": rounded,
                "aa_normal_4_5": ratio >= 4.5,
                "aa_large_3_0": ratio >= 3.0,
                "aaa_normal_7_0": ratio >= 7.0,
                "aaa_large_4_5": ratio >= 4.5,
            }))
        } else {
            None
        };

        let mut wcag = json!({
            "relative_luminance": (lum * 10000.0).round() / 10000.0,
            "contrast_vs_white": (contrast_white * 100.0).round() / 100.0,
            "contrast_vs_black": (contrast_black * 100.0).round() / 100.0,
            "recommended_foreground": if contrast_white >= contrast_black { "#FFFFFF" } else { "#000000" },
        });
        if let Some(pair) = wcag_pair {
            wcag["pair_check"] = pair;
        }

        let structured = json!({
            "hex": hex,
            "rgb": format!("rgb({r}, {g}, {b})"),
            "rgba": format!("rgba({r}, {g}, {b}, {a:.2})"),
            "hsl": format!("hsl({h:.1}, {:.1}%, {:.1}%)", s * 100.0, l * 100.0),
            "oklch": format!("oklch({:.2}% {:.4} {:.2})", ok_l * 100.0, ok_c, ok_h),
            "cmyk": format!("cmyk({:.0}%, {:.0}%, {:.0}%, {:.0}%)", cmyk_c * 100.0, cmyk_m * 100.0, cmyk_y * 100.0, cmyk_k * 100.0),
            "gpui_hsla": format!("hsla({:.4}, {s:.4}, {l:.4}, {a:.2})", h / 360.0),
            "channels": { "r": r, "g": g, "b": b, "alpha": a },
            "wcag": wcag,
            "tailwind_scale": tailwind_scale,
        });

        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn parse_alpha(token: &str, original: &str) -> ToolResult<f64> {
    let val = if let Some(pct) = token.strip_suffix('%') {
        pct.parse::<f64>().map_err(|_| bad_color(original))? / 100.0
    } else {
        token.parse::<f64>().map_err(|_| bad_color(original))?
    };
    if !val.is_finite() {
        return Err(bad_color(original));
    }
    Ok(val.clamp(0.0, 1.0))
}

fn parse_css_color(s: &str) -> ToolResult<(u8, u8, u8, f64)> {
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.is_ascii() {
            return Err(bad_color(s));
        }
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).map_err(|_| bad_color(s))? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).map_err(|_| bad_color(s))? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).map_err(|_| bad_color(s))? * 17;
                Ok((r, g, b, 1.0))
            }
            4 => {
                let r = u8::from_str_radix(&hex[0..1], 16).map_err(|_| bad_color(s))? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).map_err(|_| bad_color(s))? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).map_err(|_| bad_color(s))? * 17;
                let a = u8::from_str_radix(&hex[3..4], 16).map_err(|_| bad_color(s))? * 17;
                Ok((r, g, b, (a as f64) / 255.0))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).map_err(|_| bad_color(s))?;
                let g = u8::from_str_radix(&hex[2..4], 16).map_err(|_| bad_color(s))?;
                let b = u8::from_str_radix(&hex[4..6], 16).map_err(|_| bad_color(s))?;
                Ok((r, g, b, 1.0))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).map_err(|_| bad_color(s))?;
                let g = u8::from_str_radix(&hex[2..4], 16).map_err(|_| bad_color(s))?;
                let b = u8::from_str_radix(&hex[4..6], 16).map_err(|_| bad_color(s))?;
                let a = u8::from_str_radix(&hex[6..8], 16).map_err(|_| bad_color(s))?;
                Ok((r, g, b, (a as f64) / 255.0))
            }
            _ => Err(bad_color(s)),
        };
    }

    let low = s.to_ascii_lowercase();
    if let Some(inner) = low
        .strip_prefix("rgba(")
        .or_else(|| low.strip_prefix("rgb("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        if matches!(parts.len(), 3 | 4) {
            let r: u8 = parts[0].parse().map_err(|_| bad_color(s))?;
            let g: u8 = parts[1].parse().map_err(|_| bad_color(s))?;
            let b: u8 = parts[2].parse().map_err(|_| bad_color(s))?;
            let a: f64 = match parts.get(3) {
                Some(tok) => parse_alpha(tok, s)?,
                None => 1.0,
            };
            return Ok((r, g, b, a));
        }
    }

    if let Some(inner) = low
        .strip_prefix("hsla(")
        .or_else(|| low.strip_prefix("hsl("))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner
            .split([',', ' ', '/'])
            .filter(|p| !p.is_empty())
            .collect();
        if matches!(parts.len(), 3 | 4) {
            let h: f64 = parts[0]
                .trim_end_matches("deg")
                .parse()
                .map_err(|_| bad_color(s))?;
            let sat: f64 = parts[1]
                .trim_end_matches('%')
                .parse::<f64>()
                .map_err(|_| bad_color(s))?
                / 100.0;
            let light: f64 = parts[2]
                .trim_end_matches('%')
                .parse::<f64>()
                .map_err(|_| bad_color(s))?
                / 100.0;
            let a: f64 = match parts.get(3) {
                Some(tok) => parse_alpha(tok, s)?,
                None => 1.0,
            };
            let (r, g, b) = hsl_to_rgb(
                h.rem_euclid(360.0),
                sat.clamp(0.0, 1.0),
                light.clamp(0.0, 1.0),
            );
            return Ok((r, g, b, a));
        }
    }

    Err(bad_color(s))
}

fn bad_color(s: &str) -> ToolError {
    ToolError::InvalidInput(format!(
        "unsupported CSS color `{s}` (expected `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, or `hsl(...)`)"
    ))
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d.abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - rf).abs() < 1e-9 {
        (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
    } else if (max - gf).abs() < 1e-9 {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h *= 60.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r1 + m) * 255.0).round() as u8,
        ((g1 + m) * 255.0).round() as u8,
        ((b1 + m) * 255.0).round() as u8,
    )
}

/// WCAG 2.1 relative luminance (IEC 61966-2-1 threshold `0.04045`).
fn relative_luminance(r: u8, g: u8, b: u8) -> f64 {
    let lin = |c: u8| {
        let v = c as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// Converts sRGB `[0..255]` to CSS Color 4 `OKLCH` `(L in 0..1, C >= 0, H in 0..360)`.
fn rgb_to_oklch(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let lin = |c: u8| {
        let v = c as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let lr = lin(r);
    let lg = lin(g);
    let lb = lin(b);

    let l_ = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).cbrt();
    let m_ = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).cbrt();
    let s_ = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).cbrt();

    let l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_;
    let a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
    let b_ok = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;

    let c = (a * a + b_ok * b_ok).sqrt();
    let h = if c < 1e-6 {
        0.0
    } else {
        b_ok.atan2(a).to_degrees().rem_euclid(360.0)
    };
    (l.clamp(0.0, 1.0), c, h)
}

fn rgb_to_cmyk(r: u8, g: u8, b: u8) -> (f64, f64, f64, f64) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let k = 1.0 - rf.max(gf).max(bf);
    if (1.0 - k).abs() < 1e-9 {
        return (0.0, 0.0, 0.0, 1.0);
    }
    let c = (1.0 - rf - k) / (1.0 - k);
    let m = (1.0 - gf - k) / (1.0 - k);
    let y = (1.0 - bf - k) / (1.0 - k);
    (c, m, y, k)
}

fn build_tailwind_scale(h: f64, s: f64, _l: f64) -> serde_json::Value {
    const STOPS: [(&str, f64, f64); 11] = [
        ("50", 0.97, 0.85),
        ("100", 0.93, 0.90),
        ("200", 0.85, 0.95),
        ("300", 0.75, 0.98),
        ("400", 0.63, 1.00),
        ("500", 0.52, 1.00),
        ("600", 0.43, 1.00),
        ("700", 0.35, 0.98),
        ("800", 0.27, 0.94),
        ("900", 0.20, 0.90),
        ("950", 0.12, 0.85),
    ];
    let mut map = serde_json::Map::new();
    for (step, target_l, s_mult) in STOPS {
        let (r, g, b) = hsl_to_rgb(h, (s * s_mult).clamp(0.0, 1.0), target_l);
        map.insert(
            step.to_owned(),
            serde_json::Value::String(format!("#{r:02X}{g:02X}{b:02X}")),
        );
    }
    serde_json::Value::Object(map)
}

// ---------------------------------------------------------------------------
// 3. Unix `chmod` Permission Calculator (`chmod-calc`)
// ---------------------------------------------------------------------------

/// Converts Unix octal permissions (`755`, `4755`, `1777`) <-> symbolic (`rwsr-xr-x`, `rwxrwxrwt`).
pub struct ChmodCalcTool;

impl Tool for ChmodCalcTool {
    fn id(&self) -> &'static str {
        "chmod-calc"
    }

    fn name(&self) -> &'static str {
        "Unix chmod Permission Calculator"
    }

    fn summary(&self) -> &'static str {
        "Convert Unix octal (`755`, `4755`, `1777`) and symbolic (`rwsr-xr-x`) file permissions"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["chmod"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "chmod",
            "permissions",
            "octal",
            "unix",
            "linux",
            "rwx",
            "setuid",
            "setgid",
            "sticky",
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("755"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let s = input.try_borrow_text()?.trim().to_owned();
        let (file_type_prefix, s_clean) = if s.len() == 10
            && matches!(
                s.as_bytes()[0],
                b'-' | b'd' | b'l' | b'c' | b'b' | b'p' | b's'
            ) {
            (s.as_bytes()[0] as char, &s[1..])
        } else {
            ('-', s.as_str())
        };

        let mode: u16 = if matches!(s.len(), 3 | 4) && s.bytes().all(|b| (b'0'..=b'7').contains(&b))
        {
            u16::from_str_radix(&s, 8).map_err(|_| bad_chmod(&s))?
        } else if s_clean.len() == 9 {
            parse_symbolic_chmod(s_clean).ok_or_else(|| bad_chmod(&s))?
        } else {
            return Err(bad_chmod(&s));
        };

        let special = (mode >> 9) & 0b111;
        let setuid = special & 4 != 0;
        let setgid = special & 2 != 0;
        let sticky = special & 1 != 0;

        let owner = (mode >> 6) & 0b111;
        let group = (mode >> 3) & 0b111;
        let other = mode & 0b111;

        let sym = format!(
            "{}{}{}",
            rwx_triplet(owner, setuid, 's', 'S'),
            rwx_triplet(group, setgid, 's', 'S'),
            rwx_triplet(other, sticky, 't', 'T'),
        );

        let chmod_octal = if special != 0 {
            format!("{mode:04o}")
        } else {
            format!("{:03o}", mode & 0o777)
        };

        let structured = json!({
            "octal": format!("{:03o}", mode & 0o777),
            "octal_full": format!("{mode:04o}"),
            "symbolic": sym,
            "ls_display": format!("{file_type_prefix}{sym}"),
            "chmod_command": format!("chmod {chmod_octal} <file>"),
            "special": {
                "setuid": setuid,
                "setgid": setgid,
                "sticky": sticky,
            },
            "owner": perm_obj(owner),
            "group": perm_obj(group),
            "others": perm_obj(other),
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn bad_chmod(s: &str) -> ToolError {
    ToolError::InvalidInput(format!(
        "invalid permission `{s}`: expected 3/4-digit octal (`755`, `4755`, `1777`) or 9/10-char symbolic (`rwxr-xr-x`, `rwsr-xr-x`, `drwxrwxrwt`)"
    ))
}

fn parse_symbolic_chmod(s: &str) -> Option<u16> {
    let b = s.as_bytes();
    if b.len() != 9 {
        return None;
    }
    let mut mode = 0u16;
    for (group_ix, chunk) in b.as_chunks::<3>().0.iter().enumerate() {
        let mut bits = 0u16;
        match chunk[0] {
            b'r' => bits |= 4,
            b'-' => {}
            _ => return None,
        }
        match chunk[1] {
            b'w' => bits |= 2,
            b'-' => {}
            _ => return None,
        }
        match (group_ix, chunk[2]) {
            (_, b'x') => bits |= 1,
            (_, b'-') => {}
            (0, b's') => {
                bits |= 1;
                mode |= 0o4000;
            }
            (0, b'S') => mode |= 0o4000,
            (1, b's') => {
                bits |= 1;
                mode |= 0o2000;
            }
            (1, b'S') => mode |= 0o2000,
            (2, b't') => {
                bits |= 1;
                mode |= 0o1000;
            }
            (2, b'T') => mode |= 0o1000,
            _ => return None,
        }
        mode |= bits << ((2 - group_ix) * 3);
    }
    Some(mode)
}

fn rwx_triplet(bits: u16, special: bool, special_with_x: char, special_no_x: char) -> String {
    let exec_ch = match (bits & 1 != 0, special) {
        (true, true) => special_with_x,
        (false, true) => special_no_x,
        (true, false) => 'x',
        (false, false) => '-',
    };
    format!(
        "{}{}{}",
        if bits & 4 != 0 { 'r' } else { '-' },
        if bits & 2 != 0 { 'w' } else { '-' },
        exec_ch
    )
}

fn perm_obj(bits: u16) -> serde_json::Value {
    json!({
        "read": bits & 4 != 0,
        "write": bits & 2 != 0,
        "execute": bits & 1 != 0,
    })
}
