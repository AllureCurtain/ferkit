//! HTML / SVG -> React JSX converter, SVG optimizer & CSS Data URI generator (`svg-jsx`).

use std::sync::OnceLock;

use regex::Regex;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts HTML or SVG markup into React JSX (`className`, `htmlFor`, camelCase SVG attributes,
/// `style={{ ... }}`), minifies SVG markup, or emits ready-to-use CSS `background-image: url(...)`.
pub struct SvgJsxTool;

impl Tool for SvgJsxTool {
    fn id(&self) -> &'static str {
        "svg-jsx"
    }

    fn name(&self) -> &'static str {
        "HTML/SVG -> JSX & CSS Data URI"
    }

    fn summary(&self) -> &'static str {
        "Convert HTML/SVG into React JSX components, optimize/minify SVG, or build CSS SVG Data URIs"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["html-to-jsx", "svg-to-jsx", "svg-to-css"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "svg", "html", "jsx", "tsx", "react", "css", "data-uri", "optimize", "minify",
            "frontend",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Convert markup to JSX fragment, wrap in a React TSX component, minify SVG, or emit CSS Data URI",
                vec!["to-jsx", "to-react-component", "svg-minify", "svg-to-css"],
                "to-jsx",
            ),
            OptionSpec::text_opt(
                "component_name",
                "Component Name",
                "React function component name used in `to-react-component` mode",
                "IconComponent",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("mode", "to-jsx") {
            "svg-to-css" => (Some("html"), Some("css")),
            "svg-minify" => (Some("html"), Some("html")),
            _ => (Some("html"), Some("typescript")),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("mode", "to-jsx") {
            "svg-to-css" => "css",
            "svg-minify" => "svg",
            _ => "tsx",
        }
    }

    fn preview_kind(&self, options: &ToolOptions) -> PreviewKind {
        match options.get_str("mode", "to-jsx") {
            "svg-minify" => PreviewKind::Svg,
            _ => PreviewKind::None,
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("<svg class=\"icon\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M9 12l2 2 4-4\"/></svg>"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "to-jsx");
        let comp_name = options.get_str("component_name", "IconComponent").trim();
        let comp_name = if comp_name.is_empty() {
            "IconComponent"
        } else {
            comp_name
        };

        match mode {
            "to-jsx" => {
                let jsx = html_svg_to_jsx(trimmed);
                Ok(ToolOutput::text(jsx))
            }
            "to-react-component" => {
                let jsx = html_svg_to_jsx(trimmed);
                let indented: String = jsx
                    .lines()
                    .map(|l| format!("    {l}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                let tsx = format!(
                    "import type {{ SVGProps }} from 'react';\n\nexport function {comp_name}(props: SVGProps<SVGSVGElement>) {{\n  return (\n{indented}\n  );\n}}\n"
                );
                Ok(ToolOutput::text(tsx))
            }
            "svg-minify" => {
                let orig_bytes = trimmed.len();
                let minified = minify_svg(trimmed);
                let saved = orig_bytes.saturating_sub(minified.len());
                let pct = if orig_bytes == 0 {
                    0.0
                } else {
                    (saved as f64 / orig_bytes as f64) * 100.0
                };
                Ok(ToolOutput::with_structured(
                    minified,
                    json!({
                        "original_bytes": orig_bytes,
                        "saved_bytes": saved,
                        "savings_percent": (pct * 100.0).round() / 100.0,
                    }),
                ))
            }
            "svg-to-css" => {
                let min = minify_svg(trimmed);
                let encoded = encode_svg_uri_minimal(&min);
                let data_uri = format!("data:image/svg+xml,{encoded}");
                let css = format!(
                    "/* Compact URL-encoded SVG Data URI ({} bytes) */\n.icon {{\n  background-image: url(\"{data_uri}\");\n  background-repeat: no-repeat;\n  background-size: contain;\n}}\n",
                    data_uri.len()
                );
                Ok(ToolOutput::with_structured(
                    css,
                    json!({"data_uri": data_uri, "bytes": data_uri.len()}),
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn comment_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?s)<!--.*?-->").expect("valid comment regex"))
}

fn xml_decl_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?s)<\?xml.*?\?>").expect("valid xml decl regex"))
}

fn style_attr_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"\bstyle="([^"]*)""#).expect("valid style attr regex"))
}

fn attr_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b([a-zA-Z][a-zA-Z0-9:-]*)\s*=").expect("valid attr name regex"))
}

fn void_tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"<(area|base|br|col|embed|hr|img|input|link|meta|param|source|track|wbr)\b([^>]*)>",
        )
        .expect("valid void tag regex")
    })
}

fn html_svg_to_jsx(src: &str) -> String {
    // 1. Convert HTML comments to JSX comments
    let mut out = comment_re()
        .replace_all(src, |caps: &regex::Captures<'_>| {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            let inner = full
                .trim_start_matches("<!--")
                .trim_end_matches("-->")
                .trim();
            format!("{{/* {inner} */}}")
        })
        .into_owned();

    // Strip <?xml ...?>
    out = xml_decl_re().replace_all(&out, "").into_owned();

    // 2. Convert inline `style="color: red; font-size: 14px"` -> `style={{ color: "red", fontSize: "14px" }}`
    out = style_attr_re()
        .replace_all(&out, |caps: &regex::Captures<'_>| {
            let raw_style = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let mut entries = Vec::new();
            for decl in raw_style.split(';') {
                let d = decl.trim();
                if d.is_empty() {
                    continue;
                }
                if let Some((prop, val)) = d.split_once(':') {
                    let key = kebab_to_camel(prop.trim());
                    let v = val.trim().replace('"', "\\\"");
                    entries.push(format!("{key}: \"{v}\""));
                }
            }
            format!("style={{{{ {} }}}}", entries.join(", "))
        })
        .into_owned();

    // 3. Convert HTML/SVG attribute names to React JSX equivalents
    out = attr_name_re()
        .replace_all(&out, |caps: &regex::Captures<'_>| {
            let name = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let mapped = map_jsx_attr(name);
            format!("{mapped}=")
        })
        .into_owned();

    // 4. Close HTML void tags cleanly (`<input ...>` -> `<input ... />`)
    out = void_tag_re()
        .replace_all(&out, |caps: &regex::Captures<'_>| {
            let tag = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let attrs = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            if attrs.trim_end().ends_with('/') {
                format!("<{tag}{attrs}>")
            } else {
                format!("<{tag}{} />", attrs.trim_end())
            }
        })
        .into_owned();

    out.trim().to_owned()
}

fn map_jsx_attr(name: &str) -> String {
    match name {
        "class" => "className".into(),
        "for" => "htmlFor".into(),
        "tabindex" => "tabIndex".into(),
        "readonly" => "readOnly".into(),
        "maxlength" => "maxLength".into(),
        "colspan" => "colSpan".into(),
        "rowspan" => "rowSpan".into(),
        "contenteditable" => "contentEditable".into(),
        "crossorigin" => "crossOrigin".into(),
        "autocomplete" => "autoComplete".into(),
        "autofocus" => "autoFocus".into(),
        "viewbox" => "viewBox".into(),
        "preserveaspectratio" => "preserveAspectRatio".into(),
        "xmlns:xlink" => "xmlnsXlink".into(),
        "xlink:href" => "xlinkHref".into(),
        "xml:space" => "xmlSpace".into(),
        _ if name.starts_with("data-") || name.starts_with("aria-") => name.to_owned(),
        _ if name.contains('-') || name.contains(':') => kebab_to_camel(name),
        _ => name.to_owned(),
    }
}

fn kebab_to_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut upper_next = false;
    for c in s.chars() {
        if c == '-' || c == ':' {
            upper_next = true;
        } else if upper_next {
            out.extend(c.to_uppercase());
            upper_next = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn minify_svg(src: &str) -> String {
    let no_comments = comment_re().replace_all(src, "");
    let no_decl = xml_decl_re().replace_all(&no_comments, "");
    let mut out = String::with_capacity(no_decl.len());
    let mut prev_ws = false;
    for c in no_decl.trim().chars() {
        if c.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(c);
            prev_ws = false;
        }
    }
    out.replace("> <", "><")
        .replace(" />", "/>")
        .trim()
        .to_owned()
}

/// Minimal RFC-friendly encoding for CSS `data:image/svg+xml,...` URIs (smaller than Base64).
fn encode_svg_uri_minimal(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + 32);
    for c in svg.chars() {
        match c {
            '"' => out.push('\''),
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '{' => out.push_str("%7B"),
            '}' => out.push_str("%7D"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '\n' | '\r' => {}
            other => out.push(other),
        }
    }
    out
}
