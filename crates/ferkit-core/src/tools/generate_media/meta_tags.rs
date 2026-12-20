//! SEO Meta Tags, Open Graph, Twitter Card, JSON-LD & `robots.txt` Generator (`meta-tags`).

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Generates complete HTML SEO, Open Graph (`og:*`), Twitter Card, Schema.org JSON-LD,
/// and `robots.txt` snippets from simple `key: value` or JSON page metadata.
pub struct MetaTagsTool;

impl Tool for MetaTagsTool {
    fn id(&self) -> &'static str {
        "meta-tags"
    }

    fn name(&self) -> &'static str {
        "SEO, Open Graph & robots.txt Gen"
    }

    fn summary(&self) -> &'static str {
        "Generate HTML SEO meta tags, Open Graph, Twitter Cards, Schema.org JSON-LD, or robots.txt"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["og-tags", "seo-meta", "robots-txt"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "seo",
            "meta",
            "opengraph",
            "og",
            "twitter",
            "jsonld",
            "schema",
            "robots",
            "html",
            "head",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Output Type",
            "Generate HTML head meta tags, Schema.org JSON-LD, or robots.txt",
            vec!["html-meta", "json-ld", "robots-txt"],
            "html-meta",
        )]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("mode", "html-meta") {
            "json-ld" => (None, Some("json")),
            "robots-txt" => (None, None),
            _ => (None, Some("html")),
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("title: FerKit — Native Rust + GPUI Developer Toolbox\ndescription: 112 offline developer tools in a single native app, CLI, and MCP server.\nurl: https://ferkit.dev\nimage: https://ferkit.dev/og-card.png\nauthor: @ferkit_dev"))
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

        let fields = parse_kv_or_json(trimmed)?;
        let mode = options.get_str("mode", "html-meta");

        let title = get_f(
            &fields,
            &["title", "name"],
            "FerKit — Native Developer Toolbox",
        );
        let desc = get_f(
            &fields,
            &["description", "summary"],
            "Zero-telemetry native desktop, CLI, and MCP developer toolbox.",
        );
        let url = get_f(&fields, &["url", "canonical"], "https://example.com/");
        let image = get_f(
            &fields,
            &["image", "og_image"],
            "https://example.com/og-cover.png",
        );
        let site_name = get_f(&fields, &["site_name", "site"], &title);
        let author = get_f(&fields, &["author", "twitter"], "");
        let og_type = get_f(&fields, &["type", "og_type"], "website");
        let locale = get_f(&fields, &["locale"], "en_US");
        let theme_color = get_f(&fields, &["theme_color", "color"], "#111827");

        match mode {
            "html-meta" => {
                let mut lines = vec![
                    "<!-- Primary Meta Tags -->".to_owned(),
                    format!("<title>{}</title>", esc_html(&title)),
                    format!(r#"<meta name="title" content="{}" />"#, esc_attr(&title)),
                    format!(
                        r#"<meta name="description" content="{}" />"#,
                        esc_attr(&desc)
                    ),
                    format!(
                        r#"<meta name="theme-color" content="{}" />"#,
                        esc_attr(&theme_color)
                    ),
                    format!(r#"<link rel="canonical" href="{}" />"#, esc_attr(&url)),
                    String::new(),
                    "<!-- Open Graph / Facebook / Slack / Discord -->".to_owned(),
                    format!(
                        r#"<meta property="og:type" content="{}" />"#,
                        esc_attr(&og_type)
                    ),
                    format!(r#"<meta property="og:url" content="{}" />"#, esc_attr(&url)),
                    format!(
                        r#"<meta property="og:title" content="{}" />"#,
                        esc_attr(&title)
                    ),
                    format!(
                        r#"<meta property="og:description" content="{}" />"#,
                        esc_attr(&desc)
                    ),
                    format!(
                        r#"<meta property="og:image" content="{}" />"#,
                        esc_attr(&image)
                    ),
                    format!(
                        r#"<meta property="og:site_name" content="{}" />"#,
                        esc_attr(&site_name)
                    ),
                    format!(
                        r#"<meta property="og:locale" content="{}" />"#,
                        esc_attr(&locale)
                    ),
                    String::new(),
                    "<!-- Twitter / X Card -->".to_owned(),
                    r#"<meta name="twitter:card" content="summary_large_image" />"#.to_owned(),
                    format!(
                        r#"<meta name="twitter:url" content="{}" />"#,
                        esc_attr(&url)
                    ),
                    format!(
                        r#"<meta name="twitter:title" content="{}" />"#,
                        esc_attr(&title)
                    ),
                    format!(
                        r#"<meta name="twitter:description" content="{}" />"#,
                        esc_attr(&desc)
                    ),
                    format!(
                        r#"<meta name="twitter:image" content="{}" />"#,
                        esc_attr(&image)
                    ),
                ];
                if !author.is_empty() {
                    lines.push(format!(
                        r#"<meta name="twitter:creator" content="{}" />"#,
                        esc_attr(&author)
                    ));
                }
                Ok(ToolOutput::text(lines.join("\n")))
            }
            "json-ld" => {
                let schema_type = get_f(&fields, &["schema_type"], "WebSite");
                let mut ld = json!({
                    "@context": "https://schema.org",
                    "@type": schema_type,
                    "name": title,
                    "description": desc,
                    "url": url,
                    "image": image,
                });
                if !author.is_empty() {
                    ld["author"] = json!({"@type": "Person", "name": author});
                }
                let body = serde_json::to_string_pretty(&ld)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                let snippet = format!("<script type=\"application/ld+json\">\n{body}\n</script>");
                Ok(ToolOutput::with_structured(snippet, ld))
            }
            "robots-txt" => {
                let disallow = get_f(&fields, &["disallow"], "/admin/, /api/internal/");
                let sitemap = get_f(
                    &fields,
                    &["sitemap"],
                    &format!("{}/sitemap.xml", url.trim_end_matches('/')),
                );
                let mut lines = vec![
                    "# robots.txt generated by FerKit".to_owned(),
                    "User-agent: *".to_owned(),
                    "Allow: /".to_owned(),
                ];
                for p in disallow.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    lines.push(format!("Disallow: {p}"));
                }
                lines.push(String::new());
                lines.push(format!("Sitemap: {sitemap}"));
                Ok(ToolOutput::text(lines.join("\n")))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn parse_kv_or_json(raw: &str) -> ToolResult<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    if raw.starts_with('{') {
        let v: Value = serde_json::from_str(raw)
            .map_err(|e| ToolError::InvalidInput(format!("invalid JSON metadata: {e}")))?;
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                let s = val
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| val.to_string());
                map.insert(k.to_ascii_lowercase(), s);
            }
        }
        return Ok(map);
    }
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once(':') {
            map.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    Ok(map)
}

fn get_f(map: &BTreeMap<String, String>, keys: &[&str], default: &str) -> String {
    for k in keys {
        if let Some(v) = map.get(*k) {
            if !v.is_empty() {
                return v.clone();
            }
        }
    }
    default.to_owned()
}

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn esc_attr(s: &str) -> String {
    esc_html(s).replace('"', "&quot;")
}
