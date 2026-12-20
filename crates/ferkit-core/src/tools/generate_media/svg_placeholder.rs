//! Customizable SVG Placeholder Image & Data URI Generator (`svg-placeholder`).

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput};

/// Generates crisp vector SVG placeholder images (and Base64 / URL-encoded Data URIs)
/// for frontend mockups, wireframes, and documentation.
pub struct SvgPlaceholderTool;

impl Tool for SvgPlaceholderTool {
    fn id(&self) -> &'static str {
        "svg-placeholder"
    }

    fn name(&self) -> &'static str {
        "SVG Placeholder Generator"
    }

    fn summary(&self) -> &'static str {
        "Generate custom-sized SVG placeholder images and ready-to-paste Data URIs / HTML img tags"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["img-placeholder", "svg-dummy", "dummy-image"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "svg",
            "placeholder",
            "mockup",
            "wireframe",
            "image",
            "data-uri",
            "html",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::int_opt(
                "width",
                "Width (px)",
                "Placeholder width in pixels",
                640,
                Some(16),
                Some(4096),
            ),
            OptionSpec::int_opt(
                "height",
                "Height (px)",
                "Placeholder height in pixels",
                360,
                Some(16),
                Some(4096),
            ),
            OptionSpec::text_opt(
                "bg_color",
                "Background Color",
                "Hex or CSS color for background",
                "#1e293b",
            )
            .as_compact(),
            OptionSpec::text_opt(
                "fg_color",
                "Text Color",
                "Hex or CSS color for foreground label",
                "#e2e8f0",
            )
            .as_compact(),
            OptionSpec::select_opt(
                "format",
                "Output Format",
                "Emit raw SVG markup, Base64 Data URI, or HTML <img> snippet",
                vec!["svg", "data-uri", "html-img"],
                "svg",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("format", "svg") {
            "svg" | "html-img" => (None, Some("html")),
            _ => (None, None),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("format", "svg") {
            "svg" | "data-uri" => "svg",
            "html-img" => "html",
            _ => "txt",
        }
    }

    fn preview_kind(&self, options: &ToolOptions) -> PreviewKind {
        match options.get_str("format", "svg") {
            "svg" | "data-uri" | "html-img" => PreviewKind::Svg,
            _ => PreviewKind::None,
        }
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let width = options.get_i64("width", 640).clamp(16, 4096) as usize;
        let height = options.get_i64("height", 360).clamp(16, 4096) as usize;
        let bg = sanitize_css_color(options.get_str("bg_color", "#1e293b"));
        let fg = sanitize_css_color(options.get_str("fg_color", "#e2e8f0"));
        let format = options.get_str("format", "svg");

        let custom_label = input.try_to_text().unwrap_or_default();
        let label_raw = custom_label.trim();
        let label = if label_raw.is_empty() {
            format!("{width} × {height}")
        } else {
            label_raw.to_owned()
        };
        let escaped_label = escape_xml(&label);
        let font_size = ((width.min(height) as f64) * 0.14)
            .clamp(12.0, 72.0)
            .round() as usize;

        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">\n  <rect width=\"100%\" height=\"100%\" fill=\"{bg}\"/>\n  <rect x=\"1\" y=\"1\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{fg}\" stroke-opacity=\"0.2\" stroke-dasharray=\"6 4\"/>\n  <text x=\"50%\" y=\"50%\" dominant-baseline=\"middle\" text-anchor=\"middle\" font-family=\"system-ui, -apple-system, sans-serif\" font-size=\"{font_size}\" font-weight=\"600\" fill=\"{fg}\">{escaped_label}</text>\n</svg>",
            width.saturating_sub(2),
            height.saturating_sub(2)
        );
        let data_uri = format!(
            "data:image/svg+xml;base64,{}",
            STANDARD.encode(svg.as_bytes())
        );

        let rendered = match format {
            "svg" => svg.clone(),
            "data-uri" => data_uri.clone(),
            "html-img" => format!(
                "<img src=\"{data_uri}\" width=\"{width}\" height=\"{height}\" alt=\"{escaped_label}\" />"
            ),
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
                "width": width,
                "height": height,
                "bg_color": bg,
                "fg_color": fg,
                "label": label,
                "data_uri": data_uri,
                "svg_bytes": svg.len(),
            }),
        ))
    }
}

fn sanitize_css_color(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '#' | '(' | ')' | ',' | '.' | '%' | ' ' | '-')
        })
        .collect();
    if cleaned.is_empty() {
        "#1e293b".to_owned()
    } else {
        cleaned
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
