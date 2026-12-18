//! Offline CSS, HTML, and JavaScript formatter & minifier (`code-format`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

const HTML_VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Pretty-prints or minifies CSS, HTML, and JavaScript/TypeScript code offline.
pub struct CodeFormatTool;

impl Tool for CodeFormatTool {
    fn id(&self) -> &'static str {
        "code-format"
    }

    fn name(&self) -> &'static str {
        "CSS / HTML / JS Formatter"
    }

    fn summary(&self) -> &'static str {
        "Pretty-print or minify CSS, HTML, and JavaScript/TypeScript code offline"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "css-format",
            "html-format",
            "js-format",
            "css-minify",
            "html-minify",
            "js-minify",
            "beautify",
        ]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "css",
            "html",
            "js",
            "javascript",
            "format",
            "minify",
            "pretty",
            "beautify",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "language",
                "Language",
                "Source language (`auto` infers HTML, CSS, or JavaScript)",
                vec!["auto", "css", "html", "js"],
                "auto",
            ),
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Format with indentation or minify whitespace/comments",
                vec!["pretty", "minify"],
                "pretty",
            ),
            OptionSpec::int_opt(
                "indent",
                "Indent Spaces",
                "Spaces per indentation level in pretty mode",
                2,
                Some(2),
                Some(8),
            ),
        ]
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let lang_opt = options.get_str("language", "auto");
        let mode = options.get_str("mode", "pretty");
        let indent = options.get_i64("indent", 2).clamp(2, 8) as usize;

        let lang = if lang_opt == "auto" {
            detect_code_lang(&raw)
        } else {
            lang_opt
        };

        let result = match (lang, mode) {
            ("css", "pretty") => format_css(&raw, indent),
            ("css", "minify") => minify_css(&raw),
            ("html", "pretty") => format_html(&raw, indent),
            ("html", "minify") => minify_html(&raw),
            ("js", "pretty") => format_js(&raw, indent),
            ("js", "minify") => minify_js(&raw),
            (_, other_mode) if other_mode != "pretty" && other_mode != "minify" => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: format!("unsupported mode `{other_mode}`"),
                });
            }
            (other_lang, _) => {
                return Err(ToolError::InvalidOption {
                    key: "language".to_owned(),
                    reason: format!("unsupported language `{other_lang}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(
            result.clone(),
            json!({
                "language": lang,
                "mode": mode,
                "input_bytes": raw.len(),
                "output_bytes": result.len(),
            }),
        ))
    }
}

fn detect_code_lang(raw: &str) -> &'static str {
    let t = raw.trim();
    if t.starts_with("<!") || t.starts_with('<') && t.contains('>') {
        return "html";
    }
    if t.contains("function ")
        || t.contains("const ")
        || t.contains("let ")
        || t.contains("=>")
        || t.contains("import ")
        || t.contains("export ")
    {
        return "js";
    }
    if t.contains('{') && t.contains(':') && t.contains('}') {
        return "css";
    }
    "js"
}

fn format_css(src: &str, indent_size: usize) -> String {
    let mut out = String::with_capacity(src.len() + 64);
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut in_quote: Option<u8> = None;
    let mut paren_depth = 0usize;

    let push_indent = |s: &mut String, d: usize| {
        for _ in 0..d * indent_size {
            s.push(' ');
        }
    };

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                i += 1;
                out.push(bytes[i] as char);
            } else if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        // Block comment /* ... */
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            push_indent(&mut out, depth);
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push_str(&src[start..i]);
            out.push('\n');
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        match b {
            b'(' => {
                paren_depth += 1;
                out.push('(');
            }
            b')' => {
                paren_depth = paren_depth.saturating_sub(1);
                out.push(')');
            }
            b'{' => {
                while out.ends_with(' ') || out.ends_with('\t') {
                    out.pop();
                }
                out.push_str(" {\n");
                depth += 1;
                push_indent(&mut out, depth);
            }
            b'}' => {
                while out.ends_with(' ') || out.ends_with('\t') || out.ends_with('\n') {
                    out.pop();
                }
                depth = depth.saturating_sub(1);
                out.push('\n');
                push_indent(&mut out, depth);
                out.push_str("}\n");
                if depth == 0 {
                    out.push('\n');
                } else {
                    push_indent(&mut out, depth);
                }
            }
            b';' if paren_depth == 0 => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(";\n");
                push_indent(&mut out, depth);
            }
            b',' if depth == 0 && paren_depth == 0 => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(",\n");
                push_indent(&mut out, depth);
            }
            b':' if depth > 0 && paren_depth == 0 => {
                // Keep pseudo-selectors (`::before`, `:hover`) compact if not inside declaration
                out.push(':');
                let next_is_colon = bytes.get(i + 1) == Some(&b':');
                if !next_is_colon {
                    out.push(' ');
                }
            }
            b' ' | b'\t' | b'\r' | b'\n' => {
                if !out.is_empty()
                    && !out.ends_with(' ')
                    && !out.ends_with('\n')
                    && !out.ends_with('(')
                {
                    out.push(' ');
                }
            }
            _ => out.push(b as char),
        }
        i += 1;
    }

    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn minify_css(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut in_quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                i += 1;
                out.push(bytes[i] as char);
            } else if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            let prev = out.as_bytes().last().copied().unwrap_or(b' ');
            if !matches!(
                prev,
                b' ' | b'{' | b'}' | b':' | b';' | b',' | b'>' | b'+' | b'~' | b'('
            ) {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if matches!(
            b,
            b'{' | b'}' | b':' | b';' | b',' | b'>' | b'+' | b'~' | b')'
        ) && out.ends_with(' ')
        {
            out.pop();
        }
        if b == b'}' && out.ends_with(';') {
            out.pop();
        }
        out.push(b as char);
        i += 1;
    }
    out.trim().to_owned()
}

fn format_html(src: &str, indent_size: usize) -> String {
    let mut out = String::with_capacity(src.len() + 64);
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut in_raw_tag: Option<String> = None;

    while i < bytes.len() {
        if let Some(ref raw_tag) = in_raw_tag {
            let close_needle = format!("</{raw_tag}");
            if let Some(pos) = src[i..].to_ascii_lowercase().find(&close_needle) {
                out.push_str(&src[i..i + pos]);
                i += pos;
                in_raw_tag = None;
                continue;
            }
            out.push_str(&src[i..]);
            break;
        }

        if bytes[i] == b'<' {
            let end_rel = src[i..].find('>').unwrap_or(src.len() - i - 1);
            let tag = &src[i..=i + end_rel];
            let inner = tag[1..tag.len() - 1].trim();
            if inner.starts_with('/') {
                depth = depth.saturating_sub(1);
                push_html_line(&mut out, depth, indent_size, tag);
            } else if inner.starts_with('!') || inner.starts_with('?') {
                push_html_line(&mut out, depth, indent_size, tag);
            } else {
                let tag_name = inner
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let self_closing =
                    inner.ends_with('/') || HTML_VOID_ELEMENTS.contains(&tag_name.as_str());
                push_html_line(&mut out, depth, indent_size, tag);
                if !self_closing {
                    if matches!(tag_name.as_str(), "pre" | "script" | "style" | "textarea") {
                        in_raw_tag = Some(tag_name);
                    }
                    depth += 1;
                }
            }
            i += end_rel + 1;
        } else {
            let next_lt = src[i..].find('<').unwrap_or(src.len() - i);
            let text = src[i..i + next_lt].trim();
            if !text.is_empty() {
                push_html_line(&mut out, depth, indent_size, text);
            }
            i += next_lt;
        }
    }

    out.trim().to_owned()
}

fn push_html_line(out: &mut String, depth: usize, indent_size: usize, content: &str) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for _ in 0..depth * indent_size {
        out.push(' ');
    }
    out.push_str(content);
    out.push('\n');
}

fn minify_html(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let bytes = src.as_bytes();
    while i < bytes.len() {
        if src[i..].starts_with("<!--") {
            if let Some(end) = src[i + 4..].find("-->") {
                i = i + 4 + end + 3;
                continue;
            }
            break;
        }
        if bytes[i] == b'<' {
            let end_rel = src[i..].find('>').unwrap_or(src.len() - i - 1);
            let tag = &src[i..=i + end_rel];
            // Collapse whitespace inside tag attributes while preserving quotes.
            let mut in_q: Option<char> = None;
            let mut prev_ws = false;
            for c in tag.chars() {
                if let Some(q) = in_q {
                    out.push(c);
                    if c == q {
                        in_q = None;
                    }
                } else if c == '"' || c == '\'' {
                    in_q = Some(c);
                    prev_ws = false;
                    out.push(c);
                } else if c.is_whitespace() {
                    if !prev_ws {
                        out.push(' ');
                        prev_ws = true;
                    }
                } else {
                    prev_ws = false;
                    out.push(c);
                }
            }
            i += end_rel + 1;
        } else {
            let next_lt = src[i..].find('<').unwrap_or(src.len() - i);
            let chunk = &src[i..i + next_lt];
            let trimmed = chunk.trim();
            if !trimmed.is_empty() {
                let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
                out.push_str(&collapsed);
            }
            i += next_lt;
        }
    }
    out
}

fn format_js(src: &str, indent_size: usize) -> String {
    let mut out = String::with_capacity(src.len() + 64);
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut depth = 0usize;
    let mut paren_depth = 0usize;
    let mut in_quote: Option<char> = None;

    let push_indent = |s: &mut String, d: usize| {
        for _ in 0..d * indent_size {
            s.push(' ');
        }
    };

    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                out.push(chars[i]);
            } else if c == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        // Line comment
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                out.push(chars[i]);
                i += 1;
            }
            out.push('\n');
            push_indent(&mut out, depth);
            i += 1;
            continue;
        }
        // Block comment
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            out.push_str("/*");
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                out.push(chars[i]);
                i += 1;
            }
            out.push_str("*/\n");
            push_indent(&mut out, depth);
            i = (i + 2).min(chars.len());
            continue;
        }
        if matches!(c, '"' | '\'' | '`') {
            in_quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        match c {
            '(' => {
                paren_depth += 1;
                out.push('(');
            }
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                out.push(')');
            }
            '{' => {
                if !out.ends_with(' ') && !out.ends_with('\n') && !out.ends_with('(') {
                    out.push(' ');
                }
                out.push_str("{\n");
                depth += 1;
                push_indent(&mut out, depth);
            }
            '}' => {
                while out.ends_with(' ') || out.ends_with('\t') {
                    out.pop();
                }
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                depth = depth.saturating_sub(1);
                push_indent(&mut out, depth);
                out.push('}');
                let next_non_ws = chars[i + 1..]
                    .iter()
                    .find(|ch| !ch.is_whitespace())
                    .copied();
                if !matches!(next_non_ws, Some(';' | ',' | ')' | '.' | ']')) {
                    out.push('\n');
                    push_indent(&mut out, depth);
                }
            }
            ';' if paren_depth == 0 => {
                out.push_str(";\n");
                push_indent(&mut out, depth);
            }
            ',' if paren_depth == 0 && depth > 0 => {
                out.push_str(",\n");
                push_indent(&mut out, depth);
            }
            ' ' | '\t' | '\r' | '\n' => {
                if !out.is_empty()
                    && !out.ends_with(' ')
                    && !out.ends_with('\n')
                    && !out.ends_with('(')
                {
                    out.push(' ');
                }
            }
            _ => out.push(c),
        }
        i += 1;
    }

    out.lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn minify_js(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut in_quote: Option<char> = None;

    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                out.push(chars[i]);
            } else if c == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        // Strip // line comments (keep newline as statement boundary)
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        // Strip /* */ block comments
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        if matches!(c, '"' | '\'' | '`') {
            in_quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            let prev = out.chars().last();
            let next = chars[i + 1..]
                .iter()
                .find(|ch| !ch.is_whitespace())
                .copied();
            if let (Some(p), Some(n)) = (prev, next) {
                let need_space = (is_ident_char(p) && is_ident_char(n))
                    || (p == '+' && n == '+')
                    || (p == '-' && n == '-');
                if need_space && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out.trim().to_owned()
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}
