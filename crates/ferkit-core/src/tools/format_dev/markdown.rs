//! Markdown -> Sanitized HTML / GitHub-style TOC / Plain Text (`markdown-html`) powered by `markdown` (markdown-rs).

use markdown::{mdast, to_html_with_options, to_mdast, CompileOptions, Options, ParseOptions};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts GFM Markdown (headings, fenced code, tables, lists, blockquotes, links, images)
/// into sanitized HTML, GitHub-style TOC, or plain text.
pub struct MarkdownHtmlTool;

impl Tool for MarkdownHtmlTool {
    fn id(&self) -> &'static str {
        "markdown-html"
    }

    fn name(&self) -> &'static str {
        "Markdown to HTML & TOC"
    }

    fn summary(&self) -> &'static str {
        "Convert Markdown (GFM headings, fenced code, lists, tables, links) to sanitized HTML, TOC, or plain text"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["markdown", "md-to-html", "md-toc"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["markdown", "md", "html", "toc", "gfm", "commonmark"]
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("html-to-markdown")
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Output Mode",
            "Render sanitized HTML fragment, extract GitHub-anchor Table of Contents, or strip to plain text",
            vec!["html", "toc", "plain-text"],
            "html",
        )]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let out_lang = match options.get_str("mode", "html") {
            "html" => Some("html"),
            "toc" => Some("markdown"),
            _ => None,
        };
        (Some("markdown"), out_lang)
    }

    fn preview_kind(&self, options: &ToolOptions) -> PreviewKind {
        match options.get_str("mode", "html") {
            "html" => PreviewKind::Html,
            "toc" => PreviewKind::Markdown,
            _ => PreviewKind::None,
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("# FerKit Architecture\n\n> Offline, deterministic, GPU-accelerated developer toolbox.\n\n## Core Features\n- Zero-copy `Rope` text buffers\n- Built-in **MCP Server** (`ferkit mcp`)\n- CyberChef-style [Recipe Pipelines](https://github.com/AllureCurtain/ferkit)\n\n```rust\nlet reg = ToolRegistry::with_builtin_tools();\n```"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let mode = options.get_str("mode", "html");

        match mode {
            "toc" => {
                let ast = parse_mdast(&raw)?;
                let mut headings = Vec::new();
                collect_headings(&ast, &mut headings, cancel)?;
                let toc_lines: Vec<String> = headings
                    .iter()
                    .map(|(depth, title)| {
                        let slug = slugify_anchor(title);
                        let indent = "  ".repeat((*depth as usize).saturating_sub(1));
                        format!("{indent}- [{title}](#{slug})")
                    })
                    .collect();
                let out = toc_lines.join("\n");
                Ok(ToolOutput::with_structured(
                    out.clone(),
                    json!({ "mode": "toc", "headings": toc_lines.len(), "toc": out }),
                ))
            }
            "plain-text" => {
                let ast = parse_mdast(&raw)?;
                let mut plain = String::with_capacity(raw.len());
                collect_plain_text(&ast, &mut plain, cancel)?;
                Ok(ToolOutput::text(tidy_plain_text(&plain)))
            }
            "html" => {
                let html = render_markdown_to_html(&raw)?;
                cancel.check()?;
                Ok(ToolOutput::text(html))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported markdown mode `{other}`"),
            }),
        }
    }
}

pub(super) fn parse_mdast(raw: &str) -> ToolResult<mdast::Node> {
    to_mdast(raw, &ParseOptions::gfm())
        .map_err(|err| ToolError::InvalidInput(format!("markdown parse error: {err}")))
}

pub(super) fn render_markdown_to_html(raw: &str) -> ToolResult<String> {
    // GFM options keep `allow_dangerous_html = false` and `allow_dangerous_protocol = false`,
    // so raw HTML is escaped and `javascript:` / `data:` URLs are dropped.
    let options = Options {
        parse: ParseOptions::gfm(),
        compile: CompileOptions {
            allow_dangerous_html: false,
            allow_dangerous_protocol: false,
            ..CompileOptions::gfm()
        },
    };
    let html = to_html_with_options(raw, &options)
        .map_err(|err| ToolError::InvalidInput(format!("markdown parse error: {err}")))?;
    Ok(finalize_html(&html))
}

/// Post-processes markdown-rs HTML output for backwards compatibility with the previous
/// renderer: heading `id="slug"` anchors, `<hr>` (instead of `<hr />`), and inline
/// `style="text-align:…"` on table cells (instead of `align="…"`).
fn finalize_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(pos) = rest.find("<h") {
        let bytes = rest.as_bytes();
        let is_heading_open = pos + 3 < bytes.len()
            && (b'1'..=b'6').contains(&bytes[pos + 2])
            && bytes[pos + 3] == b'>';
        if !is_heading_open {
            out.push_str(&rest[..pos + 2]);
            rest = &rest[pos + 2..];
            continue;
        }
        let level = bytes[pos + 2] as char;
        let close = format!("</h{level}>");
        let content_start = pos + 4;
        let Some(close_rel) = rest[content_start..].find(&close) else {
            out.push_str(&rest[..content_start]);
            rest = &rest[content_start..];
            continue;
        };
        let inner = &rest[content_start..content_start + close_rel];
        let slug = slugify_anchor(&strip_html_tags(inner));
        out.push_str(&rest[..pos]);
        out.push_str(&format!("<h{level} id=\"{slug}\">{inner}{close}"));
        rest = &rest[content_start + close_rel + close.len()..];
    }
    out.push_str(rest);

    let mut out = out.replace("<hr />", "<hr>");
    for align in ["left", "center", "right"] {
        for tag in ["th", "td"] {
            out = out.replace(
                &format!("<{tag} align=\"{align}\">"),
                &format!("<{tag} style=\"text-align:{align}\">"),
            );
        }
    }
    out
}

/// Extracts visible text from already-escaped inline HTML for heading slug generation.
fn strip_html_tags(fragment: &str) -> String {
    let mut text = String::with_capacity(fragment.len());
    let mut in_tag = false;
    let mut chars = fragment.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            '&' if !in_tag => {
                let mut entity = String::from("&");
                while entity.len() < 10 {
                    match chars.peek() {
                        Some(&next) if next != ';' && next != '&' && next != '<' => {
                            entity.push(next);
                            chars.next();
                        }
                        Some(&';') => {
                            entity.push(';');
                            chars.next();
                            break;
                        }
                        _ => break,
                    }
                }
                match entity.as_str() {
                    "&amp;" => text.push('&'),
                    "&lt;" => text.push('<'),
                    "&gt;" => text.push('>'),
                    "&quot;" => text.push('"'),
                    "&#39;" | "&#x27;" => text.push('\''),
                    other => text.push_str(other),
                }
            }
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    text
}

pub(super) fn collect_headings(
    node: &mdast::Node,
    out: &mut Vec<(u8, String)>,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    if let mdast::Node::Heading(heading) = node {
        let mut title = String::new();
        for child in &heading.children {
            collect_inline_text(child, &mut title);
        }
        out.push((heading.depth, title.trim().to_owned()));
        return Ok(());
    }
    if let Some(children) = node.children() {
        for child in children {
            collect_headings(child, out, cancel)?;
        }
    }
    Ok(())
}

fn collect_inline_text(node: &mdast::Node, out: &mut String) {
    match node {
        mdast::Node::Text(text) => out.push_str(&text.value),
        mdast::Node::InlineCode(code) => out.push_str(&code.value),
        mdast::Node::InlineMath(math) => out.push_str(&math.value),
        mdast::Node::Image(image) => out.push_str(&image.alt),
        mdast::Node::Html(html) => out.push_str(&html.value),
        mdast::Node::Break(_) => out.push(' '),
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    collect_inline_text(child, out);
                }
            }
        }
    }
}

fn collect_plain_text(
    node: &mdast::Node,
    out: &mut String,
    cancel: &CancellationToken,
) -> ToolResult<()> {
    cancel.check()?;
    match node {
        mdast::Node::Text(text) => out.push_str(&text.value),
        mdast::Node::InlineCode(code) => out.push_str(&code.value),
        mdast::Node::InlineMath(math) => out.push_str(&math.value),
        mdast::Node::Math(math) => {
            out.push_str(&math.value);
            out.push('\n');
        }
        mdast::Node::Code(code) => {
            out.push_str(code.value.trim_end_matches('\n'));
            out.push('\n');
        }
        mdast::Node::Image(image) => out.push_str(&image.alt),
        mdast::Node::Break(_) => out.push('\n'),
        mdast::Node::ThematicBreak(_) => out.push_str("\n---\n"),
        mdast::Node::Heading(heading) => {
            for child in &heading.children {
                collect_plain_text(child, out, cancel)?;
            }
            out.push('\n');
        }
        mdast::Node::Paragraph(paragraph) => {
            for child in &paragraph.children {
                collect_plain_text(child, out, cancel)?;
            }
            out.push('\n');
        }
        mdast::Node::TableCell(cell) => {
            for child in &cell.children {
                collect_plain_text(child, out, cancel)?;
            }
            out.push('\t');
        }
        mdast::Node::TableRow(row) => {
            let start = out.len();
            for child in &row.children {
                collect_plain_text(child, out, cancel)?;
            }
            if out.len() > start && out.ends_with('\t') {
                out.pop();
            }
            out.push('\n');
        }
        mdast::Node::ListItem(_) | mdast::Node::Blockquote(_) => {
            if let Some(children) = node.children() {
                for child in children {
                    collect_plain_text(child, out, cancel)?;
                }
            }
            out.push('\n');
        }
        _ => {
            if let Some(children) = node.children() {
                for child in children {
                    collect_plain_text(child, out, cancel)?;
                }
            }
        }
    }
    Ok(())
}

fn tidy_plain_text(raw: &str) -> String {
    let mut lines = Vec::new();
    let mut blank_run = 0usize;
    for line in raw.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.trim().is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blank_run = 0;
            lines.push(trimmed_end.to_owned());
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

pub(super) fn slugify_anchor(title: &str) -> String {
    let mut slug = String::new();
    for ch in title.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
        } else if (ch.is_whitespace() || ch == '-') && !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}
