//! Standards-compliant Code 128B & EAN-13 Barcode Generator (`barcode-gen`).

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Code 128 symbol bit patterns (11 modules each; index 0..=105; index 106 = STOP with 13 modules).
const CODE128_PATTERNS: &[&str; 107] = &[
    "11011001100",
    "11001101100",
    "11001100110",
    "10010011000",
    "10010001100",
    "10001001100",
    "10011001000",
    "10011000100",
    "10001100100",
    "11001001000",
    "11001000100",
    "11000100100",
    "10110011100",
    "10011011100",
    "10011001110",
    "10111001100",
    "10011101100",
    "10011100110",
    "11001110010",
    "11001011100",
    "11001001110",
    "11011100100",
    "11001110100",
    "11101101110",
    "11101001100",
    "11100101100",
    "11100100110",
    "11101100100",
    "11100110100",
    "11100110010",
    "11011011000",
    "11011000110",
    "11000110110",
    "10100011000",
    "10001011000",
    "10001000110",
    "10110001000",
    "10001101000",
    "10001100010",
    "11010001000",
    "11000101000",
    "11000100010",
    "10110111000",
    "10110001110",
    "10001101110",
    "10111011000",
    "10111000110",
    "10001110110",
    "11101110110",
    "11010001110",
    "11000101110",
    "11011101000",
    "11011100010",
    "11011101110",
    "11101011000",
    "11101000110",
    "11100010110",
    "11101101000",
    "11101100010",
    "11100011010",
    "11101111010",
    "11001000010",
    "11110001010",
    "10100110000",
    "10100001100",
    "10010110000",
    "10010000110",
    "10000101100",
    "10000100110",
    "10110010000",
    "10110000100",
    "10011010000",
    "10011000010",
    "10000110100",
    "10000110010",
    "11000010010",
    "11001010000",
    "11110111010",
    "11000010100",
    "10001111010",
    "10100111100",
    "10010111100",
    "10010011110",
    "10111100100",
    "10011110100",
    "10011110010",
    "11110100100",
    "11110010100",
    "11110010010",
    "11011011110",
    "11011110110",
    "11110110110",
    "10101111000",
    "10100011110",
    "10001011110",
    "10111101000",
    "10111100010",
    "11110101000",
    "11110100010",
    "10111011110",
    "10111101110",
    "11101011110",
    "11110101110",
    "11010000100",
    "11010010000",
    "11010011100",
    "1100011101011",
];

const EAN_L: [&str; 10] = [
    "0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011",
    "0110111", "0001011",
];
const EAN_G: [&str; 10] = [
    "0100111", "0110011", "0011011", "0100001", "0011101", "0111001", "0000101", "0010001",
    "0001001", "0010111",
];
const EAN_R: [&str; 10] = [
    "1110010", "1100110", "1101100", "1000010", "1011100", "1001110", "1010000", "1000100",
    "1001000", "1110100",
];
const EAN_PARITY: [&str; 10] = [
    "LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL",
    "LGGLGL",
];

/// Generates standards-compliant Code 128B or EAN-13 barcodes as SVG, SVG Data URI, or Unicode bars.
pub struct BarcodeGenTool;

impl Tool for BarcodeGenTool {
    fn id(&self) -> &'static str {
        "barcode-gen"
    }

    fn name(&self) -> &'static str {
        "Barcode Generator"
    }

    fn summary(&self) -> &'static str {
        "Generate Code 128B, Code 39, EAN, UPC-A or Data Matrix codes as crisp SVG, SVG Data URI, or terminal Unicode bars"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["barcode", "code128", "ean13"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "barcode",
            "code128",
            "ean13",
            "svg",
            "inventory",
            "sku",
            "upc",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "symbology",
                "Symbology",
                "Code 128B, Code 39, EAN, UPC-A or Data Matrix ECC 200",
                vec!["code128", "ean13", "code39", "ean8", "upca", "datamatrix"],
                "code128",
            ),
            OptionSpec::select_opt(
                "format",
                "Output Format",
                "Render as raw SVG, Base64 SVG Data URI, or Unicode terminal blocks",
                vec!["svg", "svg-data-uri", "unicode"],
                "svg",
            ),
            OptionSpec::int_opt(
                "height",
                "Bar Height (px)",
                "SVG bar height in pixels",
                80,
                Some(32),
                Some(240),
            ),
            OptionSpec::bool_opt(
                "show_label",
                "Show Human Label",
                "Render human-readable text below the SVG bars",
                true,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        if options.get_str("format", "svg") == "svg" {
            (None, Some("html"))
        } else {
            (None, None)
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("format", "svg") {
            "svg" | "svg-data-uri" => "svg",
            _ => "txt",
        }
    }

    fn preview_kind(&self, options: &ToolOptions) -> PreviewKind {
        match options.get_str("format", "svg") {
            "svg" | "svg-data-uri" => PreviewKind::Svg,
            _ => PreviewKind::None,
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FERKIT-2026"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let payload = raw.trim();
        if payload.is_empty() {
            return Err(ToolError::InvalidInput(
                "provide text (Code 128) or 12/13 digits (EAN-13) to encode".to_owned(),
            ));
        }

        let symbology = options.get_str("symbology", "code128");
        let format = options.get_str("format", "svg");
        let height = options.get_i64("height", 80).clamp(32, 240) as usize;
        let show_label = options.get_bool("show_label", true);

        if symbology == "datamatrix" {
            return data_matrix(payload, format);
        }
        let (bits, label, checksum) = match symbology {
            "code128" => encode_code128b(payload)?,
            "ean13" | "ean8" | "upca" => encode_retail(payload, symbology)?,
            "code39" => encode_code39(payload)?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "symbology".to_owned(),
                    reason: format!("unsupported symbology `{other}`"),
                });
            }
        };

        let svg = render_barcode_svg(&bits, &label, height, show_label);
        let rendered = match format {
            "svg" => svg.clone(),
            "svg-data-uri" => format!(
                "data:image/svg+xml;base64,{}",
                STANDARD.encode(svg.as_bytes())
            ),
            "unicode" => render_barcode_unicode(&bits, &label),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "format".to_owned(),
                    reason: format!("unsupported format `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(
            rendered,
            json!({
                "symbology": symbology,
                "label": label,
                "checksum": (symbology!="code39").then_some(checksum),
                "modules": bits.len(),
                "format": format,
            }),
        ))
    }
}

fn encode_code128b(payload: &str) -> ToolResult<(String, String, usize)> {
    if payload.len() > 80 {
        return Err(ToolError::InvalidInput(
            "Code 128 payload should be 80 characters or fewer".to_owned(),
        ));
    }
    let mut codes = Vec::with_capacity(payload.len() + 3);
    codes.push(104usize); // START B
    let mut weighted_sum = 104usize;
    for (idx, b) in payload.bytes().enumerate() {
        if !(32..=126).contains(&b) {
            return Err(ToolError::InvalidInput(format!(
                "Code 128B supports printable ASCII 32..=126 (invalid byte 0x{b:02x})"
            )));
        }
        let code = (b - 32) as usize;
        codes.push(code);
        weighted_sum += code * (idx + 1);
    }
    let check = weighted_sum % 103;
    codes.push(check);
    codes.push(106); // STOP

    let mut bits = String::with_capacity(codes.len() * 11 + 2);
    for c in codes {
        bits.push_str(CODE128_PATTERNS[c]);
    }
    Ok((bits, payload.to_owned(), check))
}

fn encode_code39(payload: &str) -> ToolResult<(String, String, usize)> {
    // ISO 16388. Each mask describes nine alternating bars and spaces, wide first bit 8.
    const CHARS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%*";
    const MASKS: [u16; 44] = [
        0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064, 0x109, 0x049, 0x148,
        0x019, 0x118, 0x058, 0x00d, 0x10c, 0x04c, 0x01c, 0x103, 0x043, 0x142, 0x013, 0x112, 0x052,
        0x007, 0x106, 0x046, 0x016, 0x181, 0x0c1, 0x1c0, 0x091, 0x190, 0x0d0, 0x085, 0x184, 0x0c4,
        0x0a8, 0x0a2, 0x08a, 0x02a, 0x094,
    ];
    if payload.contains('*') {
        return Err(ToolError::InvalidInput(
            "Code 39 reserves * for the start and stop marks".into(),
        ));
    }
    let mut bits = String::new();
    for ch in format!("*{payload}*").chars() {
        let index = CHARS
            .find(ch)
            .ok_or_else(|| ToolError::InvalidInput(format!("Invalid Code 39 character {ch}")))?;
        if !bits.is_empty() {
            bits.push('0');
        }
        for i in 0..9 {
            let width = if MASKS[index] & (1 << (8 - i)) == 0 {
                1
            } else {
                3
            };
            bits.extend(std::iter::repeat_n(
                if i % 2 == 0 { '1' } else { '0' },
                width,
            ));
        }
    }
    Ok((bits, payload.into(), 0))
}

fn data_matrix(text: &str, format: &str) -> ToolResult<ToolOutput> {
    let code = datamatrix::DataMatrix::encode_str(text, datamatrix::SymbolList::default())
        .map_err(|e| ToolError::InvalidInput(format!("Data Matrix: {e:?}")))?;
    let bitmap = code.bitmap();
    let (w, h) = (bitmap.width(), bitmap.height());
    let rendered = if format == "unicode" {
        bitmap.unicode()
    } else {
        let mut path = String::new();
        for (x, y) in bitmap.pixels() {
            path.push_str(&format!("M{} {}h1v1h-1z", x + 2, y + 2));
        }
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}" shape-rendering="crispEdges"><rect width="100%" height="100%" fill="white"/><path d="{path}"/></svg>"#,
            (w + 4) * 6,
            (h + 4) * 6,
            w + 4,
            h + 4
        );
        if format == "svg-data-uri" {
            format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
        } else {
            svg
        }
    };
    Ok(ToolOutput::with_structured(
        rendered,
        json!({"symbology":"datamatrix","width":w,"height":h,"modules":w*h,"format":format,"label":text}),
    ))
}

fn encode_retail(raw: &str, symbology: &str) -> ToolResult<(String, String, usize)> {
    let (name, len) = match symbology {
        "ean8" => ("EAN-8", 8),
        "upca" => ("UPC-A", 12),
        _ => ("EAN-13", 13),
    };
    let mut digits: Vec<u8> = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| {
            c.to_digit(10)
                .map(|v| v as u8)
                .ok_or_else(|| ToolError::InvalidInput(format!("{name} expects digits")))
        })
        .collect::<ToolResult<_>>()?;
    if !(len - 1..=len).contains(&digits.len()) {
        return Err(ToolError::InvalidInput(format!(
            "{name} requires {} or {len} digits",
            len - 1
        )));
    }
    let sum: usize = digits[..len - 1]
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| usize::from(d) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    let check = (10 - sum % 10) % 10;
    if digits.len() == len && digits.pop() != Some(check as u8) {
        return Err(ToolError::InvalidInput(format!(
            "{name} check digit mismatch: expected {check}"
        )));
    }
    digits.push(check as u8);
    let label = digits.iter().map(|d| (b'0' + d) as char).collect();
    let parity = if len == 13 {
        EAN_PARITY[digits.remove(0) as usize].as_bytes()
    } else {
        b"LLLLLL"
    };
    let (left, right) = digits.split_at(digits.len() / 2);
    let mut bits = String::from("101");
    for (&d, &p) in left.iter().zip(parity) {
        bits.push_str(if p == b'L' {
            EAN_L[d as usize]
        } else {
            EAN_G[d as usize]
        });
    }
    bits.push_str("01010");
    for &d in right {
        bits.push_str(EAN_R[d as usize]);
    }
    bits.push_str("101");
    Ok((bits, label, check))
}

fn render_barcode_svg(bits: &str, label: &str, bar_height: usize, show_label: bool) -> String {
    let quiet = 10usize;
    let module_w = 2usize;
    let total_w = (bits.len() + quiet * 2) * module_w;
    let label_h = if show_label { 24 } else { 0 };
    let total_h = bar_height + 16 + label_h;

    let mut rects = String::new();
    let bytes = bits.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'1' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'1' {
                i += 1;
            }
            let x = (quiet + start) * module_w;
            let w = (i - start) * module_w;
            rects.push_str(&format!(
                "  <rect x=\"{x}\" y=\"8\" width=\"{w}\" height=\"{bar_height}\" fill=\"#111111\"/>"
            ));
            rects.push('\n');
        } else {
            i += 1;
        }
    }

    let escaped_label = label
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let label_svg = if show_label {
        let text_y = bar_height + 28;
        let center_x = total_w / 2;
        format!(
            "  <text x=\"{center_x}\" y=\"{text_y}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"14\" fill=\"#111111\">{escaped_label}</text>\n"
        )
    } else {
        String::new()
    };

    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w}\" height=\"{total_h}\" viewBox=\"0 0 {total_w} {total_h}\">\n  <rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>\n{rects}{label_svg}</svg>"
    )
}

fn render_barcode_unicode(bits: &str, label: &str) -> String {
    let row: String = bits
        .bytes()
        .map(|b| if b == b'1' { '█' } else { ' ' })
        .collect();
    let mut lines = vec![row.clone(), row.clone(), row.clone(), row];
    lines.push(String::new());
    lines.push(format!("  {label}"));
    lines.join("\n")
}
