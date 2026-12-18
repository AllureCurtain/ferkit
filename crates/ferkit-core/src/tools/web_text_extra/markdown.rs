//! Markdown -> Sanitized HTML / GitHub-style TOC / Plain Text (`markdown-html`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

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
                let mut toc_lines = Vec::new();
                let mut in_fence = false;
                for (idx, line) in raw.lines().enumerate() {
                    if idx.is_multiple_of(2048) {
                        cancel.check()?;
                    }
                    let trimmed = line.trim_start();
                    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                        in_fence = !in_fence;
                        continue;
                    }
                    if in_fence {
                        continue;
                    }
                    if let Some((level, title)) = parse_md_heading(trimmed) {
                        let slug = slugify_anchor(title);
                        let indent = "  ".repeat(level.saturating_sub(1));
                        toc_lines.push(format!("{indent}- [{title}](#{slug})"));
                    }
                }
                let out = toc_lines.join("\n");
                Ok(ToolOutput::with_structured(
                    out.clone(),
                    json!({ "mode": "toc", "headings": toc_lines.len(), "toc": out }),
                ))
            }
            "plain-text" => {
                let plain = strip_markdown_to_plain(&raw);
                Ok(ToolOutput::text(plain))
            }
            "html" => {
                let html = render_markdown_to_html(&raw, cancel)?;
                Ok(ToolOutput::text(html))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported markdown mode `{other}`"),
            }),
        }
    }
}

fn parse_md_heading(trimmed: &str) -> Option<(usize, &str)> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &trimmed[hashes..];
        if let Some(title) = rest.strip_prefix(' ') {
            return Some((hashes, title.trim().trim_end_matches('#').trim()));
        }
    }
    None
}

fn is_horizontal_rule(trimmed: &str) -> bool {
    let chars: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    chars.len() >= 3
        && (chars.iter().all(|&c| c == '-')
            || chars.iter().all(|&c| c == '*')
            || chars.iter().all(|&c| c == '_'))
}

fn parse_ordered_list_item(trimmed: &str) -> Option<&str> {
    let digit_end = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_end == 0 || digit_end > 9 {
        return None;
    }
    let rest = &trimmed[digit_end..];
    rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))
}

fn slugify_anchor(title: &str) -> String {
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

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Strict URL allowlist sanitizer: permits only `http://`, `https://`, `mailto:`, `#fragment`,
/// and relative URLs (no scheme before `/`, `?`, `#`), blocking `javascript:`, `data:`, `vbscript:`,
/// control-char obfuscation, and HTML-entity-obfuscated schemes.
fn sanitize_url(raw_href: &str) -> String {
    let trimmed = raw_href.trim();
    if trimmed.is_empty() {
        return "#".to_owned();
    }
    // Strip ASCII control chars & whitespace when inspecting scheme to defeat `java\tscript:` etc.
    let normalized: String = trimmed
        .chars()
        .filter(|c| !c.is_ascii_control() && !c.is_whitespace())
        .collect();
    let lower = normalized.to_ascii_lowercase();

    let allowed = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with('#')
        || lower.starts_with('/')
        || lower.starts_with("./")
        || lower.starts_with("../")
        || !has_scheme_prefix(&lower);

    if allowed {
        escape_html(trimmed)
    } else {
        "#".to_owned()
    }
}

fn has_scheme_prefix(s: &str) -> bool {
    // Reject entity-encoded colons like `javascript&#58;` or `javascript&colon;`
    if s.contains("&#") || s.contains("&colon") {
        return true;
    }
    match s.find(':') {
        None => false,
        Some(colon_idx) => {
            let before = &s[..colon_idx];
            !before.contains('/') && !before.contains('?') && !before.contains('#')
        }
    }
}

fn find_balanced_paren(chars: &[char]) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, &c) in chars.iter().enumerate() {
        match c {
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    return Some(idx);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn render_inline_md(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut i = 0usize;

    while i < chars.len() {
        // Backslash escape for punctuation
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            out.push_str(&escape_html(&chars[i + 1].to_string()));
            i += 2;
            continue;
        }
        // Inline code
        if chars[i] == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '`') {
                let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                out.push_str("<code>");
                out.push_str(&escape_html(&inner));
                out.push_str("</code>");
                i += end + 2;
                continue;
            }
        }
        // Image `![alt](url)`
        if chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some((alt, href, consumed)) = parse_link_or_image(&chars[i + 1..]) {
                let safe_src = sanitize_url(&href);
                let safe_alt = escape_html(&alt);
                out.push_str(&format!("<img src=\"{safe_src}\" alt=\"{safe_alt}\">"));
                i += 1 + consumed;
                continue;
            }
        }
        // Link `[label](url)`
        if chars[i] == '[' {
            if let Some((label, href, consumed)) = parse_link_or_image(&chars[i..]) {
                let safe_href = sanitize_url(&href);
                let rendered_label = render_inline_md(&label);
                out.push_str(&format!("<a href=\"{safe_href}\">{rendered_label}</a>"));
                i += consumed;
                continue;
            }
        }
        // Strikethrough `~~text~~`
        if i + 1 < chars.len() && chars[i] == '~' && chars[i + 1] == '~' {
            if let Some(end) = find_double_char(&chars[i + 2..], '~') {
                let inner: String = chars[i + 2..i + 2 + end].iter().collect();
                out.push_str("<del>");
                out.push_str(&render_inline_md(&inner));
                out.push_str("</del>");
                i += end + 4;
                continue;
            }
        }
        // Bold `**text**` or `__text__`
        if i + 1 < chars.len()
            && ((chars[i] == '*' && chars[i + 1] == '*')
                || (chars[i] == '_' && chars[i + 1] == '_'))
        {
            let delim = chars[i];
            if let Some(end) = find_double_char(&chars[i + 2..], delim) {
                let inner: String = chars[i + 2..i + 2 + end].iter().collect();
                out.push_str("<strong>");
                out.push_str(&render_inline_md(&inner));
                out.push_str("</strong>");
                i += end + 4;
                continue;
            }
        }
        // Emphasis `*text*` or `_text_` (avoid mid-word underscores like `foo_bar_baz`)
        if chars[i] == '*' || (chars[i] == '_' && (i == 0 || !chars[i - 1].is_alphanumeric())) {
            let delim = chars[i];
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == delim) {
                let after = i + 1 + end + 1;
                let valid_close =
                    delim == '*' || after >= chars.len() || !chars[after].is_alphanumeric();
                if end > 0 && valid_close {
                    let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                    out.push_str("<em>");
                    out.push_str(&render_inline_md(&inner));
                    out.push_str("</em>");
                    i += end + 2;
                    continue;
                }
            }
        }

        match chars[i] {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

fn parse_link_or_image(chars: &[char]) -> Option<(String, String, usize)> {
    if chars.first() != Some(&'[') {
        return None;
    }
    let close_bracket = chars[1..].iter().position(|&c| c == ']')?;
    let after_bracket = 1 + close_bracket + 1;
    if after_bracket >= chars.len() || chars[after_bracket] != '(' {
        return None;
    }
    let close_paren = find_balanced_paren(&chars[after_bracket + 1..])?;
    let label: String = chars[1..1 + close_bracket].iter().collect();
    let href: String = chars[after_bracket + 1..after_bracket + 1 + close_paren]
        .iter()
        .collect();
    Some((label, href, after_bracket + 1 + close_paren + 1))
}

fn find_double_char(slice: &[char], target: char) -> Option<usize> {
    (0..slice.len().saturating_sub(1)).find(|&idx| slice[idx] == target && slice[idx + 1] == target)
}

#[derive(Clone, Copy)]
enum ColAlign {
    None,
    Left,
    Center,
    Right,
}

impl ColAlign {
    fn attr(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Left => " style=\"text-align:left\"",
            Self::Center => " style=\"text-align:center\"",
            Self::Right => " style=\"text-align:right\"",
        }
    }
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(rest) = s.strip_prefix('|') {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix('|') {
        s = rest;
    }
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            chars.next();
            cur.push('|');
        } else if c == '|' {
            cells.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    cells.push(cur.trim().to_owned());
    cells
}

fn parse_table_separator(line: &str) -> Option<Vec<ColAlign>> {
    if !line.contains('|') {
        return None;
    }
    let cells = split_table_row(line);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for cell in cells {
        let t = cell.trim();
        if t.is_empty() {
            return None;
        }
        let left_colon = t.starts_with(':');
        let right_colon = t.ends_with(':');
        let dashes = t.trim_matches(':');
        if dashes.len() < 3 || !dashes.bytes().all(|b| b == b'-') {
            return None;
        }
        let align = match (left_colon, right_colon) {
            (true, true) => ColAlign::Center,
            (true, false) => ColAlign::Left,
            (false, true) => ColAlign::Right,
            (false, false) => ColAlign::None,
        };
        aligns.push(align);
    }
    Some(aligns)
}

#[derive(PartialEq, Eq)]
enum ListState {
    None,
    Ul,
    Ol,
}

fn render_markdown_to_html(raw: &str, cancel: &CancellationToken) -> ToolResult<String> {
    let lines: Vec<&str> = raw.lines().collect();
    let mut html = String::with_capacity(raw.len() + 64);
    let mut in_code = false;
    let mut code_fence = "```";
    let mut code_lang = String::new();
    let mut code_buf = String::new();
    let mut list_state = ListState::None;
    let mut para_buf: Vec<&str> = Vec::new();
    let mut quote_buf: Vec<&str> = Vec::new();

    let flush_para = |html: &mut String, para_buf: &mut Vec<&str>| {
        if !para_buf.is_empty() {
            let joined = para_buf.join(" ");
            html.push_str(&format!("<p>{}</p>\n", render_inline_md(&joined)));
            para_buf.clear();
        }
    };

    let flush_quote = |html: &mut String, quote_buf: &mut Vec<&str>| {
        if !quote_buf.is_empty() {
            let joined = quote_buf.join(" ");
            html.push_str(&format!(
                "<blockquote><p>{}</p></blockquote>\n",
                render_inline_md(&joined)
            ));
            quote_buf.clear();
        }
    };

    let close_list = |html: &mut String, list_state: &mut ListState| match *list_state {
        ListState::Ul => {
            html.push_str("</ul>\n");
            *list_state = ListState::None;
        }
        ListState::Ol => {
            html.push_str("</ol>\n");
            *list_state = ListState::None;
        }
        ListState::None => {}
    };

    let mut idx = 0usize;
    while idx < lines.len() {
        if idx.is_multiple_of(1024) {
            cancel.check()?;
        }
        let line = lines[idx];
        let trimmed = line.trim();

        // Fenced code blocks (` ``` ` or `~~~`)
        if (!in_code && (trimmed.starts_with("```") || trimmed.starts_with("~~~")))
            || (in_code && trimmed.starts_with(code_fence))
        {
            flush_para(&mut html, &mut para_buf);
            flush_quote(&mut html, &mut quote_buf);
            close_list(&mut html, &mut list_state);
            if in_code {
                if code_lang.is_empty() {
                    html.push_str("<pre><code>");
                } else {
                    html.push_str(&format!(
                        "<pre><code class=\"language-{}\">",
                        escape_html(&code_lang)
                    ));
                }
                html.push_str(&escape_html(&code_buf));
                html.push_str("</code></pre>\n");
                code_buf.clear();
                code_lang.clear();
                in_code = false;
            } else {
                code_fence = if trimmed.starts_with("~~~") {
                    "~~~"
                } else {
                    "```"
                };
                code_lang = trimmed[3..].trim().to_owned();
                in_code = true;
            }
            idx += 1;
            continue;
        }

        if in_code {
            code_buf.push_str(line);
            code_buf.push('\n');
            idx += 1;
            continue;
        }

        if trimmed.is_empty() {
            flush_para(&mut html, &mut para_buf);
            flush_quote(&mut html, &mut quote_buf);
            close_list(&mut html, &mut list_state);
            idx += 1;
            continue;
        }

        // GFM Table: current line has `|` and next line is a valid separator row
        if trimmed.contains('|') && idx + 1 < lines.len() {
            if let Some(aligns) = parse_table_separator(lines[idx + 1].trim()) {
                let header_cells = split_table_row(trimmed);
                if header_cells.len() == aligns.len() {
                    flush_para(&mut html, &mut para_buf);
                    flush_quote(&mut html, &mut quote_buf);
                    close_list(&mut html, &mut list_state);

                    html.push_str("<table>\n<thead>\n<tr>");
                    for (cell, align) in header_cells.iter().zip(&aligns) {
                        html.push_str(&format!(
                            "<th{}>{}</th>",
                            align.attr(),
                            render_inline_md(cell)
                        ));
                    }
                    html.push_str("</tr>\n</thead>\n<tbody>\n");

                    idx += 2;
                    while idx < lines.len() {
                        let row_line = lines[idx].trim();
                        if row_line.is_empty() || !row_line.contains('|') {
                            break;
                        }
                        let row_cells = split_table_row(row_line);
                        html.push_str("<tr>");
                        for (col_ix, align) in aligns.iter().enumerate() {
                            let cell_text = row_cells.get(col_ix).map(String::as_str).unwrap_or("");
                            html.push_str(&format!(
                                "<td{}>{}</td>",
                                align.attr(),
                                render_inline_md(cell_text)
                            ));
                        }
                        html.push_str("</tr>\n");
                        idx += 1;
                    }
                    html.push_str("</tbody>\n</table>\n");
                    continue;
                }
            }
        }

        // Headings
        if let Some((level, title)) = parse_md_heading(trimmed) {
            flush_para(&mut html, &mut para_buf);
            flush_quote(&mut html, &mut quote_buf);
            close_list(&mut html, &mut list_state);
            let slug = slugify_anchor(title);
            html.push_str(&format!(
                "<h{level} id=\"{slug}\">{}</h{level}>\n",
                render_inline_md(title)
            ));
            idx += 1;
            continue;
        }

        // Horizontal rule
        if is_horizontal_rule(trimmed) {
            flush_para(&mut html, &mut para_buf);
            flush_quote(&mut html, &mut quote_buf);
            close_list(&mut html, &mut list_state);
            html.push_str("<hr>\n");
            idx += 1;
            continue;
        }

        // Unordered list
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            flush_para(&mut html, &mut para_buf);
            flush_quote(&mut html, &mut quote_buf);
            if list_state != ListState::Ul {
                close_list(&mut html, &mut list_state);
                html.push_str("<ul>\n");
                list_state = ListState::Ul;
            }
            html.push_str(&format!("  <li>{}</li>\n", render_inline_md(item)));
            idx += 1;
            continue;
        }

        // Ordered list
        if let Some(item) = parse_ordered_list_item(trimmed) {
            flush_para(&mut html, &mut para_buf);
            flush_quote(&mut html, &mut quote_buf);
            if list_state != ListState::Ol {
                close_list(&mut html, &mut list_state);
                html.push_str("<ol>\n");
                list_state = ListState::Ol;
            }
            html.push_str(&format!("  <li>{}</li>\n", render_inline_md(item)));
            idx += 1;
            continue;
        }

        // Blockquote
        if let Some(quote) = trimmed
            .strip_prefix("> ")
            .or_else(|| (trimmed == ">").then_some(""))
        {
            flush_para(&mut html, &mut para_buf);
            close_list(&mut html, &mut list_state);
            if !quote.is_empty() {
                quote_buf.push(quote);
            }
            idx += 1;
            continue;
        }

        flush_quote(&mut html, &mut quote_buf);
        close_list(&mut html, &mut list_state);
        para_buf.push(trimmed);
        idx += 1;
    }

    flush_para(&mut html, &mut para_buf);
    flush_quote(&mut html, &mut quote_buf);
    close_list(&mut html, &mut list_state);
    if in_code {
        html.push_str("<pre><code>");
        html.push_str(&escape_html(&code_buf));
        html.push_str("</code></pre>\n");
    }
    Ok(html.trim_end().to_owned())
}

fn strip_markdown_to_plain(raw: &str) -> String {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("```") || t.starts_with("~~~") || parse_table_separator(t).is_some() {
            continue;
        }
        let cleaned = if let Some((_, title)) = parse_md_heading(t) {
            title.to_owned()
        } else if let Some(item) = parse_ordered_list_item(t) {
            item.to_owned()
        } else {
            t.strip_prefix("- ")
                .or_else(|| t.strip_prefix("* "))
                .or_else(|| t.strip_prefix("+ "))
                .or_else(|| t.strip_prefix("> "))
                .unwrap_or(t)
                .to_owned()
        };
        let stripped = strip_inline_md(&cleaned);
        lines.push(stripped);
    }
    lines.join("\n")
}

fn strip_inline_md(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some((alt, _, consumed)) = parse_link_or_image(&chars[i + 1..]) {
                out.push_str(&alt);
                i += 1 + consumed;
                continue;
            }
        }
        if chars[i] == '[' {
            if let Some((label, _, consumed)) = parse_link_or_image(&chars[i..]) {
                out.push_str(&strip_inline_md(&label));
                i += consumed;
                continue;
            }
        }
        if matches!(chars[i], '`' | '~') {
            i += 1;
            continue;
        }
        if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}
