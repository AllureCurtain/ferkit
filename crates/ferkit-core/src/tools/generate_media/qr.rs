//! QR Code & Wi-Fi Join QR Generator (`qr-generate`).

use std::io::Cursor;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use image::{GrayImage, ImageFormat, Luma};
use qrcode::render::svg;
use qrcode::render::unicode::Dense1x2;
use qrcode::{Color, EcLevel, QrCode};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Renders scannable QR codes (or Wi-Fi join QR codes) as Unicode half-blocks or SVG.
pub struct QrGenerateTool;

impl Tool for QrGenerateTool {
    fn id(&self) -> &'static str {
        "qr-generate"
    }

    fn name(&self) -> &'static str {
        "QR Code & Wi-Fi QR Generator"
    }

    fn summary(&self) -> &'static str {
        "Render scannable QR codes (or Wi-Fi join QR codes) as crisp Unicode half-blocks or vector SVG"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["qr", "qrcode", "wifi-qr"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "qr", "qrcode", "barcode", "svg", "png", "wifi", "mobile", "url",
        ]
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("qr-decode")
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "render",
                "Render Format",
                "Output format (`unicode` half-blocks, `svg` XML, or `png-data-uri` Base64 PNG)",
                vec!["unicode", "svg", "png-data-uri"],
                "unicode",
            ),
            OptionSpec::select_opt(
                "ec_level",
                "Error Correction",
                "Reed-Solomon error correction level (`L` 7%, `M` 15%, `Q` 25%, `H` 30%)",
                vec!["L", "M", "Q", "H"],
                "M",
            ),
            OptionSpec::text_opt(
                "wifi_ssid",
                "Wi-Fi SSID (Optional)",
                "When non-empty, encodes a `WIFI:` join payload using input text as the Wi-Fi password",
                "",
            ),
            OptionSpec::select_opt(
                "wifi_auth",
                "Wi-Fi Security",
                "Authentication type when `wifi_ssid` is set",
                vec!["WPA", "WEP", "nopass"],
                "WPA",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        if options.get_str("render", "unicode") == "svg" {
            (None, Some("html"))
        } else {
            (None, None)
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("render", "unicode") {
            "svg" => "svg",
            "png-data-uri" => "png",
            _ => "txt",
        }
    }

    fn preview_kind(&self, options: &ToolOptions) -> PreviewKind {
        match options.get_str("render", "unicode") {
            "svg" => PreviewKind::Svg,
            "png-data-uri" => PreviewKind::Image,
            _ => PreviewKind::None,
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("https://ferkit.dev"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let render_fmt = options.get_str("render", "unicode");
        let ec_str = options.get_str("ec_level", "M");
        let wifi_ssid = options.get_str("wifi_ssid", "").trim();
        let wifi_auth = options.get_str("wifi_auth", "WPA");

        let payload = if !wifi_ssid.is_empty() {
            let esc_ssid = escape_wifi_field(wifi_ssid);
            let esc_pwd = escape_wifi_field(raw.trim());
            if wifi_auth == "nopass" {
                format!("WIFI:T:nopass;S:{esc_ssid};;")
            } else {
                format!("WIFI:T:{wifi_auth};S:{esc_ssid};P:{esc_pwd};;")
            }
        } else if raw.trim().is_empty() {
            "https://github.com/AllureCurtain/ferkit".to_owned()
        } else {
            raw.trim().to_owned()
        };

        let ec = match ec_str {
            "L" => EcLevel::L,
            "Q" => EcLevel::Q,
            "H" => EcLevel::H,
            _ => EcLevel::M,
        };

        let code = QrCode::with_error_correction_level(payload.as_bytes(), ec).map_err(|e| {
            ToolError::InvalidInput(format!("QR payload too large or invalid: {e}"))
        })?;
        let modules = code.width();

        let (rendered, binary_opt) = match render_fmt {
            "unicode" => (code.render::<Dense1x2>().quiet_zone(true).build(), None),
            "svg" => {
                let svg_str = code
                    .render::<svg::Color>()
                    .min_dimensions(256, 256)
                    .quiet_zone(true)
                    .build();
                let bytes = svg_str.as_bytes().to_vec();
                (svg_str, Some((bytes, "image/svg+xml")))
            }
            "png-data-uri" => {
                let png_bytes = render_qr_png_bytes(&code)?;
                let uri = format!("data:image/png;base64,{}", STANDARD.encode(&png_bytes));
                (uri, Some((png_bytes, "image/png")))
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "render".to_owned(),
                    reason: format!("unsupported QR render format `{other}`"),
                });
            }
        };

        let structured = json!({
            "payload": payload,
            "render": render_fmt,
            "error_correction": ec_str,
            "matrix_width": modules,
            "output": rendered,
        });
        let mut out = ToolOutput::with_structured(rendered, structured);
        if let Some((bytes, mime)) = binary_opt {
            out = out.with_binary(bytes, mime);
        }
        Ok(out)
    }
}

fn escape_wifi_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn render_qr_png_bytes(code: &QrCode) -> ToolResult<Vec<u8>> {
    let width = code.width();
    let quiet = 4usize;
    let scale = 8usize;
    let dim = ((width + quiet * 2) * scale) as u32;
    let mut img = GrayImage::from_pixel(dim, dim, Luma([255u8]));
    let colors = code.to_colors();
    for y in 0..width {
        for x in 0..width {
            if colors[y * width + x] == Color::Dark {
                let px0 = ((x + quiet) * scale) as u32;
                let py0 = ((y + quiet) * scale) as u32;
                for dy in 0..scale as u32 {
                    for dx in 0..scale as u32 {
                        img.put_pixel(px0 + dx, py0 + dy, Luma([0u8]));
                    }
                }
            }
        }
    }
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| ToolError::Execution(format!("QR PNG encode failed: {e}")))?;
    Ok(buf.into_inner())
}
