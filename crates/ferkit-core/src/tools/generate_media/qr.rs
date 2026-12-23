//! QR Code & Wi-Fi Join QR Generator (`qr-generate`).

use std::io::Cursor;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use image::{ImageFormat, Rgba, RgbaImage};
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
            OptionSpec::text_opt("foreground","Foreground","CSS color of dark QR modules","#000000"),
            OptionSpec::text_opt("background","Background","CSS color of light QR modules","#ffffff"),
            OptionSpec::bool_opt("transparent","Transparent Background","Leave light QR modules transparent",false),
            OptionSpec::int_opt("roundness","Roundness (%)","Radius of dark modules as a percentage of half their width",0,Some(0),Some(100)),
            OptionSpec::select_opt("finder_style","Finder Style","Corner marker modules",vec!["square","rounded"],"square"),
            OptionSpec::text_opt("logo","Logo","Optional centered image data URI","").as_wide(),
            OptionSpec::int_opt("logo_size","Logo Size (%)","Logo width as a percentage of the QR matrix",18,Some(1),Some(35)),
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

        let styled = options.get_str("foreground", "#000000") != "#000000"
            || options.get_str("background", "#ffffff") != "#ffffff"
            || options.get_bool("transparent", false)
            || options.get_i64("roundness", 0) > 0
            || options.get_str("finder_style", "square") == "rounded"
            || !options.get_str("logo", "").is_empty();
        let (rendered, binary_opt) = match render_fmt {
            "svg" | "png-data-uri" if styled => {
                let (png, svg) = render_styled(&code, options, cancel)?;
                let decoded = super::qr_decode::QrDecodeTool.execute(
                    &ToolInput::Bytes(png.clone()),
                    &ToolOptions::new(),
                    cancel,
                )?;
                if decoded.text != payload {
                    return Err(ToolError::InvalidInput(
                        "Styled QR failed readback, increase contrast or reduce logo size".into(),
                    ));
                }
                if render_fmt == "svg" {
                    let bytes = svg.as_bytes().to_vec();
                    (svg, Some((bytes, "image/svg+xml")))
                } else {
                    let uri = format!("data:image/png;base64,{}", STANDARD.encode(&png));
                    (uri, Some((png, "image/png")))
                }
            }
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
                let (png_bytes, _) = render_styled(&code, options, cancel)?;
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
            "verified":styled && render_fmt!="unicode",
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

fn render_styled(
    code: &QrCode,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<(Vec<u8>, String)> {
    use image::imageops::{overlay, FilterType};
    let parse = |s: &str| {
        s.parse::<csscolorparser::Color>()
            .map(|c| Rgba(c.to_rgba8()))
            .map_err(|e| ToolError::InvalidInput(e.to_string()))
    };
    let fg = parse(o.get_str("foreground", "#000000"))?;
    let bg = if o.get_bool("transparent", false) {
        Rgba([255, 255, 255, 0])
    } else {
        parse(o.get_str("background", "#ffffff"))?
    };
    let width = code.width();
    let dim = ((width + 8) * 8) as u32;
    let mut img = RgbaImage::from_pixel(dim, dim, bg);
    let svg_mode = o.get_str("render", "") == "svg";
    let mut svg = String::new();
    if svg_mode {
        let fill = |p: Rgba<u8>| {
            format!(
                r##"fill="#{:02x}{:02x}{:02x}" fill-opacity="{}""##,
                p[0],
                p[1],
                p[2],
                p[3] as f32 / 255.
            )
        };
        svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{dim}" height="{dim}" viewBox="0 0 {dim} {dim}"><rect width="100%" height="100%" {}/><g {}>"#,
            fill(bg),
            fill(fg)
        );
    }
    let colors = code.to_colors();
    for y in 0..width {
        cancel.check()?;
        for x in 0..width {
            if colors[y * width + x] != Color::Dark {
                continue;
            }
            let finder = (x < 7 && (y < 7 || y >= width - 7)) || (x >= width - 7 && y < 7);
            let radius = if finder {
                if o.get_str("finder_style", "square") == "rounded" {
                    2.
                } else {
                    0.
                }
            } else {
                o.get_i64("roundness", 0) as f32 * 0.04
            };
            let (left, top) = (((x + 4) * 8) as u32, ((y + 4) * 8) as u32);
            if svg_mode {
                svg.push_str(&format!(
                    r#"<rect x="{left}" y="{top}" width="8" height="8" rx="{radius}"/>"#
                ));
            }
            for dy in 0..8 {
                for dx in 0..8 {
                    let dist = |v: u32| (radius - 0.5 - v.min(7 - v) as f32).max(0.);
                    if dist(dx).hypot(dist(dy)) <= radius {
                        img.put_pixel(left + dx, top + dy, fg);
                    }
                }
            }
        }
    }
    if svg_mode {
        svg.push_str("</g>");
    }
    let logo = o.get_str("logo", "").trim();
    if !logo.is_empty() {
        let (_, payload) = crate::tools::util::strip_data_uri(logo).ok_or_else(|| {
            ToolError::InvalidInput("Logo must be a base64 image data URI".into())
        })?;
        let bytes = crate::tools::util::decode_base64_auto(payload)
            .map_err(|e| ToolError::InvalidInput(e.to_string()))?;
        let size =
            ((width * 8) as u32 * o.get_i64("logo_size", 18).clamp(1, 35) as u32 / 100).max(1);
        let logo = crate::tools::raster::decode_image_bounded(&bytes, None)?
            .resize(size, size, FilterType::Lanczos3)
            .into_rgba8();
        let (w, h) = logo.dimensions();
        let (x, y) = ((dim - w) / 2, (dim - h) / 2);
        overlay(&mut img, &logo, x.into(), y.into());
        if svg_mode {
            let mut png = Cursor::new(Vec::new());
            logo.write_to(&mut png, ImageFormat::Png)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            svg.push_str(&format!(r#"<image x="{x}" y="{y}" width="{w}" height="{h}" href="data:image/png;base64,{}"/>"#,STANDARD.encode(png.into_inner())));
        }
    }
    if svg_mode {
        svg.push_str("</svg>");
    }
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok((buf.into_inner(), svg))
}
