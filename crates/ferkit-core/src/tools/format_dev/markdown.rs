//! Markdown -> Sanitized HTML / GitHub-style TOC / Plain Text (`markdown-html`) powered by `markdown` (markdown-rs).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{PreviewKind, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::markdown_shared::{
    collect_headings, collect_plain_text, parse_mdast, render_markdown_to_html, slugify_anchor,
    tidy_plain_text,
};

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
