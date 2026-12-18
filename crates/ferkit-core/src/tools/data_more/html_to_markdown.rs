//! HTML to clean GFM Markdown converter (`html-to-markdown`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::ToolResult;
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

/// Converts HTML documents or fragments into clean GitHub-Flavored Markdown (headings, emphasis,
/// fenced code blocks with language hints, lists, blockquotes, links, images, and GFM tables).
pub struct HtmlToMarkdownTool;

impl Tool for HtmlToMarkdownTool {
    fn id(&self) -> &'static str {
        "html-to-markdown"
    }

    fn name(&self) -> &'static str {
        "HTML to Markdown"
    }

    fn summary(&self) -> &'static str {
        "Convert HTML markup into clean GitHub-Flavored Markdown (headings, lists, code blocks, tables)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["html2md", "html-md", "md-from-html"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["html", "markdown", "gfm", "convert", "turndown"]
    }

    fn inverse_tool_id(&self) -> Option<&'static str> {
        Some("markdown-html")
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if !s.starts_with('<') || !s.ends_with('>') {
            return Confidence::NONE;
        }
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("<!doctype html") || lower.contains("<html") {
            return Confidence::new(0.88);
        }
        const HTML_TAGS: &[&str] = &[
            "<body", "<div", "<p>", "<p ", "<h1", "<h2", "<h3", "<ul", "<ol", "<table", "<section",
            "<article", "<a ", "<strong", "<em", "<span", "<br", "<img ",
        ];
        if s.contains("</") && HTML_TAGS.iter().any(|tag| lower.contains(tag)) {
            return Confidence::new(0.84);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "bullet",
            "List Bullet",
            "Bullet character for unordered lists",
            vec!["-", "*", "+"],
            "-",
        )]
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let html = input.try_to_text()?;
        let bullet = options.get_str("bullet", "-");
        let md = convert_html_to_markdown(&html, bullet, cancel)?;
        Ok(ToolOutput::with_structured(
            md.clone(),
            json!({
                "input_bytes": html.len(),
                "output_bytes": md.len(),
                "lines": md.lines().count(),
            }),
        ))
    }
}

#[derive(Debug, Clone)]
enum HtmlToken {
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    Close(String),
    Text(String),
}

fn tokenize_html(html: &str) -> Vec<HtmlToken> {
    let bytes = html.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Comment <!-- ... -->
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                    continue;
                }
                break;
            }
            // DOCTYPE or processing instruction
            if html[i..].starts_with("<!") || html[i..].starts_with("<?") {
                if let Some(end) = html[i..].find('>') {
                    i += end + 1;
                    continue;
                }
                break;
            }
            if let Some(end_rel) = find_tag_end(&html[i..]) {
                let raw_tag = &html[i + 1..i + end_rel];
                let trimmed = raw_tag.trim();
                if let Some(rest) = trimmed.strip_prefix('/') {
                    let name = rest
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !name.is_empty() {
                        tokens.push(HtmlToken::Close(name));
                    }
                } else if !trimmed.is_empty() {
                    let self_closing = trimmed.ends_with('/');
                    let inner = trimmed.trim_end_matches('/').trim();
                    let (name, attrs) = parse_tag_and_attrs(inner);
                    if !name.is_empty() {
                        tokens.push(HtmlToken::Open {
                            name,
                            attrs,
                            self_closing,
                        });
                    }
                }
                i += end_rel + 1;
                continue;
            }
        }

        // Plain text until next `<`
        let start = i;
        i += 1;
        while i < bytes.len() && bytes[i] != b'<' {
            i += 1;
        }
        tokens.push(HtmlToken::Text(html[start..i].to_owned()));
    }
    tokens
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut in_quote: Option<u8> = None;
    for (idx, b) in s.bytes().enumerate().skip(1) {
        if let Some(q) = in_quote {
            if b == q {
                in_quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            in_quote = Some(b);
        } else if b == b'>' {
            return Some(idx);
        }
    }
    None
}

fn parse_tag_and_attrs(inner: &str) -> (String, Vec<(String, String)>) {
    let mut chars = inner.char_indices().peekable();
    let mut name_end = inner.len();
    while let Some(&(idx, c)) = chars.peek() {
        if c.is_whitespace() {
            name_end = idx;
            break;
        }
        chars.next();
    }
    let name = inner[..name_end].to_ascii_lowercase();
    let mut rest = inner[name_end..].trim();
    let mut attrs = Vec::new();

    while !rest.is_empty() {
        let key_end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let key = rest[..key_end].trim().to_ascii_lowercase();
        rest = rest[key_end..].trim_start();
        if key.is_empty() {
            break;
        }
        if let Some(after_eq) = rest.strip_prefix('=') {
            rest = after_eq.trim_start();
            let (val, next_rest) =
                if let Some(q) = rest.chars().next().filter(|&c| c == '"' || c == '\'') {
                    let tail = &rest[1..];
                    if let Some(end_q) = tail.find(q) {
                        (
                            decode_html_entities(&tail[..end_q]),
                            tail[end_q + 1..].trim_start(),
                        )
                    } else {
                        (decode_html_entities(tail), "")
                    }
                } else {
                    let v_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                    (
                        decode_html_entities(&rest[..v_end]),
                        rest[v_end..].trim_start(),
                    )
                };
            attrs.push((key, val));
            rest = next_rest;
        } else {
            attrs.push((key, String::new()));
        }
    }
    (name, attrs)
}

fn get_attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

#[derive(Clone, Copy)]
enum ListKind {
    Unordered,
    Ordered(usize),
}

fn convert_html_to_markdown(
    html: &str,
    bullet: &str,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    let tokens = tokenize_html(html);
    let mut out = String::new();

    let mut skip_depth = 0usize;
    let mut in_pre = false;
    let mut in_code_inline = false;
    let mut blockquote_depth = 0usize;
    let mut list_stack: Vec<ListKind> = Vec::new();
    let mut link_stack: Vec<(String, usize)> = Vec::new();

    // Table accumulator
    let mut in_table = false;
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_cell: Option<String> = None;

    for (idx, tok) in tokens.into_iter().enumerate() {
        if idx % 256 == 0 {
            cancel.check()?;
        }

        match tok {
            HtmlToken::Open {
                name,
                attrs,
                self_closing,
            } => {
                if matches!(name.as_str(), "script" | "style" | "noscript" | "head") {
                    if !self_closing {
                        skip_depth += 1;
                    }
                    continue;
                }
                if skip_depth > 0 {
                    continue;
                }

                if in_table {
                    match name.as_str() {
                        "tr" => current_row.clear(),
                        "th" | "td" => current_cell = Some(String::new()),
                        "br" => {
                            if let Some(cell) = &mut current_cell {
                                cell.push(' ');
                            }
                        }
                        "code" => {
                            if let Some(cell) = &mut current_cell {
                                cell.push('`');
                            }
                        }
                        _ => {}
                    }
                    continue;
                }

                match name.as_str() {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                        let level = name.as_bytes()[1].saturating_sub(b'0') as usize;
                        ensure_blank_line(&mut out);
                        out.push_str(&"#".repeat(level));
                        out.push(' ');
                    }
                    "p" | "div" | "section" | "article" => {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        if name == "p" {
                            ensure_blank_line(&mut out);
                            push_blockquote_prefix(&mut out, blockquote_depth);
                        }
                    }
                    "br" => out.push_str("  \n"),
                    "hr" => {
                        ensure_blank_line(&mut out);
                        out.push_str("---\n\n");
                    }
                    "strong" | "b" => out.push_str("**"),
                    "em" | "i" => out.push('*'),
                    "del" | "s" | "strike" => out.push_str("~~"),
                    "pre" => {
                        ensure_blank_line(&mut out);
                        in_pre = true;
                        let lang = extract_code_lang(&attrs);
                        out.push_str("```");
                        out.push_str(lang);
                        out.push('\n');
                    }
                    "code" => {
                        if in_pre {
                            // If <pre><code class="language-rust">, inject language onto fence line.
                            let lang = extract_code_lang(&attrs);
                            if !lang.is_empty() && out.ends_with("```\n") {
                                out.truncate(out.len() - 1);
                                out.push_str(lang);
                                out.push('\n');
                            }
                        } else {
                            in_code_inline = true;
                            out.push('`');
                        }
                    }
                    "blockquote" => {
                        ensure_blank_line(&mut out);
                        blockquote_depth += 1;
                        push_blockquote_prefix(&mut out, blockquote_depth);
                    }
                    "ul" => {
                        if list_stack.is_empty() {
                            ensure_blank_line(&mut out);
                        } else if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        list_stack.push(ListKind::Unordered);
                    }
                    "ol" => {
                        if list_stack.is_empty() {
                            ensure_blank_line(&mut out);
                        } else if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        let start = get_attr(&attrs, "start")
                            .and_then(|s| s.parse::<usize>().ok())
                            .unwrap_or(1);
                        list_stack.push(ListKind::Ordered(start));
                    }
                    "li" => {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        let indent = "  ".repeat(list_stack.len().saturating_sub(1));
                        out.push_str(&indent);
                        match list_stack.last_mut() {
                            Some(ListKind::Ordered(n)) => {
                                out.push_str(&format!("{n}. "));
                                *n += 1;
                            }
                            _ => {
                                out.push_str(bullet);
                                out.push(' ');
                            }
                        }
                    }
                    "a" => {
                        let href = get_attr(&attrs, "href").unwrap_or("").to_owned();
                        out.push('[');
                        link_stack.push((href, out.len()));
                    }
                    "img" => {
                        let alt = get_attr(&attrs, "alt").unwrap_or("");
                        let src = get_attr(&attrs, "src").unwrap_or("");
                        out.push_str(&format!("![{alt}]({src})"));
                    }
                    "table" => {
                        ensure_blank_line(&mut out);
                        in_table = true;
                        table_rows.clear();
                        current_row.clear();
                        current_cell = None;
                    }
                    _ => {}
                }
            }
            HtmlToken::Close(name) => {
                if matches!(name.as_str(), "script" | "style" | "noscript" | "head") {
                    skip_depth = skip_depth.saturating_sub(1);
                    continue;
                }
                if skip_depth > 0 {
                    continue;
                }

                if in_table {
                    match name.as_str() {
                        "code" => {
                            if let Some(cell) = &mut current_cell {
                                cell.push('`');
                            }
                        }
                        "th" | "td" => {
                            if let Some(cell) = current_cell.take() {
                                current_row.push(cell.trim().replace('|', "\\|"));
                            }
                        }
                        "tr" => {
                            if !current_row.is_empty() {
                                table_rows.push(std::mem::take(&mut current_row));
                            }
                        }
                        "table" => {
                            in_table = false;
                            if !table_rows.is_empty() {
                                out.push_str(&render_gfm_table(&table_rows));
                                out.push_str("\n\n");
                            }
                            table_rows.clear();
                        }
                        _ => {}
                    }
                    continue;
                }

                match name.as_str() {
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" => {
                        out.push_str("\n\n");
                    }
                    "strong" | "b" => out.push_str("**"),
                    "em" | "i" => out.push('*'),
                    "del" | "s" | "strike" => out.push_str("~~"),
                    "pre" => {
                        if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push_str("```\n\n");
                        in_pre = false;
                    }
                    "code" => {
                        if !in_pre && in_code_inline {
                            out.push('`');
                            in_code_inline = false;
                        }
                    }
                    "blockquote" => {
                        blockquote_depth = blockquote_depth.saturating_sub(1);
                        out.push_str("\n\n");
                    }
                    "ul" | "ol" => {
                        list_stack.pop();
                        if list_stack.is_empty() {
                            out.push_str("\n\n");
                        }
                    }
                    "li" => {
                        if !out.ends_with('\n') {
                            out.push('\n');
                        }
                    }
                    "a" => {
                        if let Some((href, _)) = link_stack.pop() {
                            out.push_str(&format!("]({href})"));
                        }
                    }
                    _ => {}
                }
            }
            HtmlToken::Text(raw) => {
                if skip_depth > 0 {
                    continue;
                }
                let decoded = decode_html_entities(&raw);
                if in_table {
                    if let Some(cell) = &mut current_cell {
                        let collapsed = collapse_ws(&decoded);
                        if !collapsed.is_empty() {
                            if !cell.is_empty() && !cell.ends_with(' ') && !cell.ends_with('`') {
                                cell.push(' ');
                            }
                            cell.push_str(collapsed.trim());
                        }
                    }
                    continue;
                }
                if in_pre {
                    out.push_str(&decoded);
                } else {
                    let collapsed = collapse_ws(&decoded);
                    if collapsed.trim().is_empty() {
                        if !out.is_empty()
                            && !out.ends_with('\n')
                            && !out.ends_with(' ')
                            && !out.ends_with('[')
                            && !out.ends_with('(')
                        {
                            out.push(' ');
                        }
                    } else {
                        if out.ends_with('\n') || out.ends_with("  ") || out.is_empty() {
                            out.push_str(collapsed.trim_start());
                        } else {
                            out.push_str(&collapsed);
                        }
                    }
                }
            }
        }
    }

    Ok(normalize_blank_lines(&out))
}

fn extract_code_lang(attrs: &[(String, String)]) -> &str {
    let Some(class_val) = get_attr(attrs, "class") else {
        return "";
    };
    for tok in class_val.split_whitespace() {
        if let Some(lang) = tok
            .strip_prefix("language-")
            .or_else(|| tok.strip_prefix("lang-"))
        {
            return lang;
        }
    }
    ""
}

fn ensure_blank_line(out: &mut String) {
    if out.is_empty() {
        return;
    }
    if out.ends_with("\n\n") {
        return;
    }
    if out.ends_with('\n') {
        out.push('\n');
    } else {
        out.push_str("\n\n");
    }
}

fn push_blockquote_prefix(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("> ");
    }
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for c in s.chars() {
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
    out
}

fn normalize_blank_lines(s: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut blank_run = 0usize;
    for line in s.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !lines.is_empty() {
                lines.push("");
            }
        } else {
            blank_run = 0;
            lines.push(trimmed_end);
        }
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    lines.join("\n")
}

fn render_gfm_table(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 {
        return String::new();
    }
    let mut out = Vec::with_capacity(rows.len() + 1);
    for (idx, row) in rows.iter().enumerate() {
        let mut cells = Vec::with_capacity(cols);
        for c in 0..cols {
            cells.push(row.get(c).map(String::as_str).unwrap_or(""));
        }
        out.push(format!("| {} |", cells.join(" | ")));
        if idx == 0 {
            let sep = vec!["---"; cols];
            out.push(format!("| {} |", sep.join(" | ")));
        }
    }
    out.join("\n")
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&copy;", "©")
}
