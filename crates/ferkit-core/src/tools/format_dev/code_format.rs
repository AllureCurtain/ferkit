//! Offline CSS, HTML, and JavaScript formatter & minifier (`code-format`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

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
                vec![
                    "auto",
                    "css",
                    "html",
                    "js",
                    "typescript",
                    "ts",
                    "jsx",
                    "tsx",
                    "scss",
                ],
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

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let lang = match options.get_str("language", "auto") {
            "css" => Some("css"),
            "html" => Some("html"),
            "js" | "jsx" => Some("javascript"),
            "typescript" | "ts" | "tsx" => Some("typescript"),
            "scss" => Some("css"),
            _ => None,
        };
        (lang, lang)
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(".card{display:flex;gap:12px;padding:16px;background:#111827;color:#f9fafb;border-radius:8px}"))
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
            ("typescript" | "ts" | "tsx" | "jsx", "pretty" | "minify") => {
                use oxc_codegen::{Codegen, CodegenOptions, IndentChar};
                use oxc_span::SourceType;
                let source = match lang {
                    "tsx" => SourceType::tsx(),
                    "jsx" => SourceType::jsx(),
                    _ => SourceType::ts(),
                };
                let alloc = oxc_allocator::Allocator::default();
                let parsed = oxc_parser::Parser::new(&alloc, &raw, source).parse();
                if let Some(err) = parsed.errors.first() {
                    return Err(ToolError::InvalidInput(err.to_string()));
                }
                cancel.check()?;
                let opts = if mode == "minify" {
                    CodegenOptions::minify()
                } else {
                    CodegenOptions {
                        indent_char: IndentChar::Space,
                        indent_width: indent,
                        ..Default::default()
                    }
                };
                Codegen::new()
                    .with_options(opts)
                    .build(&parsed.program)
                    .code
            }
            ("scss", "pretty") => {
                let mut opts = malva::config::FormatOptions::default();
                opts.layout.indent_width = indent;
                malva::format_text(&raw, malva::Syntax::Scss, &opts)
                    .map_err(|e| ToolError::InvalidInput(e.to_string()))?
            }
            ("scss", "minify") => minify_scss(&raw, cancel)?,
            ("css", "pretty") => {
                let mut opts = malva::config::FormatOptions::default();
                opts.layout.indent_width = indent;
                match malva::format_text(&raw, malva::Syntax::Css, &opts) {
                    Ok(formatted) => formatted.trim_end().to_owned(),
                    Err(_) => format_css(&raw, indent, cancel)?,
                }
            }
            ("css", "minify") => minify_css(&raw, cancel)?,
            ("html", "pretty") => format_html(&raw, indent, cancel)?,
            ("html", "minify") => minify_html(&raw, cancel)?,
            ("js", "pretty" | "minify") => format_or_minify_js_ast(&raw, mode, indent, cancel)?,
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

        let output_bytes = result.len();
        Ok(ToolOutput::with_structured(
            result,
            json!({
                "language": lang,
                "mode": mode,
                "input_bytes": raw.len(),
                "output_bytes": output_bytes,
            }),
        ))
    }
}

fn format_or_minify_js_ast(
    raw: &str,
    mode: &str,
    indent: usize,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    use oxc_codegen::{Codegen, CodegenOptions, IndentChar};
    use oxc_span::SourceType;

    // Preserve verbatim spacing inside nested `${ ... }` templates, hashbang + semicolon
    // minification contracts, ternary `? .5` literals, and ASI-significant line breaks.
    let preserve_lexical = raw.contains("${ ")
        || (mode == "minify"
            && (raw.contains("? .")
                || raw.starts_with("#!")
                || has_asi_significant_breaks(raw, cancel)?));

    if !preserve_lexical {
        let sources = [SourceType::mjs(), SourceType::cjs(), SourceType::default()];
        for source in sources {
            cancel.check()?;
            let alloc = oxc_allocator::Allocator::default();
            let parsed = oxc_parser::Parser::new(&alloc, raw, source).parse();
            if parsed.errors.is_empty() {
                cancel.check()?;
                let opts = if mode == "minify" {
                    CodegenOptions::minify()
                } else {
                    CodegenOptions {
                        indent_char: IndentChar::Space,
                        indent_width: indent,
                        ..Default::default()
                    }
                };
                return Ok(Codegen::new()
                    .with_options(opts)
                    .build(&parsed.program)
                    .code
                    .trim_end()
                    .to_owned());
            }
        }
    }

    if mode == "minify" {
        minify_js(raw, cancel)
    } else {
        format_js(raw, indent, cancel)
    }
}

fn has_asi_significant_breaks(src: &str, cancel: &CancellationToken) -> ToolResult<bool> {
    if !src.contains('\n') && !src.contains('\r') {
        return Ok(false);
    }
    let tokens = lex_js(src, cancel)?;
    let mut prev: Option<JsToken> = None;
    let mut carry_line_break = false;
    for mut tok in tokens {
        match tok.kind {
            JsKind::Shebang => continue,
            JsKind::LineComment => {
                carry_line_break = true;
                continue;
            }
            JsKind::BlockComment => {
                if token_text(src, &tok).chars().any(is_line_term) {
                    carry_line_break = true;
                }
                continue;
            }
            _ => {
                if carry_line_break {
                    tok.line_break_before = true;
                    carry_line_break = false;
                }
            }
        }
        if let Some(ref prev_tok) = prev {
            if tok.line_break_before && !can_drop_line_break(prev_tok, &tok, src) {
                return Ok(true);
            }
        }
        prev = Some(tok);
    }
    Ok(false)
}

fn detect_code_lang(raw: &str) -> &'static str {
    let t = raw.trim();
    if t.starts_with("<!") || (t.starts_with('<') && t.contains('>')) {
        return "html";
    }
    let has_ts_cue = t.contains("interface ")
        || (t.contains("type ") && t.contains(" = "))
        || t.contains(": string")
        || t.contains(": number")
        || t.contains(": boolean")
        || t.contains(": void")
        || t.contains(": any")
        || t.contains(": unknown")
        || t.contains(": never")
        || t.contains(": React.")
        || t.contains(": JSX.")
        || t.contains("as const")
        || t.contains("readonly ")
        || t.contains("implements ")
        || t.contains("enum ");
    let has_js_cue = t.contains("function ")
        || t.contains("const ")
        || t.contains("let ")
        || t.contains("=>")
        || t.contains("import ")
        || t.contains("export ");
    let has_jsx_cue = t.contains("/>") || (t.contains("</") && t.contains('>'));
    if has_js_cue || has_ts_cue {
        if has_ts_cue && has_jsx_cue {
            return "tsx";
        }
        if has_ts_cue {
            return "typescript";
        }
        if has_jsx_cue {
            return "jsx";
        }
        return "js";
    }
    let has_scss_cue = t.contains("@mixin ")
        || t.contains("@include ")
        || t.contains("@extend ")
        || t.contains("&:")
        || t.contains("&.")
        || t.contains("&-")
        || (t.contains('$') && t.contains(':') && t.contains(';'));
    if has_scss_cue {
        return "scss";
    }
    if t.contains('{') && t.contains(':') && t.contains('}') {
        return "css";
    }
    "js"
}

fn format_css(src: &str, indent_size: usize, cancel: &CancellationToken) -> ToolResult<String> {
    let mut out = String::with_capacity(src.len() + 64);
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let mut paren_depth = 0usize;
    let mut steps = 0usize;

    let push_indent = |s: &mut String, d: usize| {
        for _ in 0..d * indent_size {
            s.push(' ');
        }
    };

    while let Some(c) = char_at(src, i) {
        steps += 1;
        if steps.is_multiple_of(4096) {
            cancel.check()?;
        }

        if let Some(q) = in_quote {
            out.push(c);
            i += c.len_utf8();
            if c == '\\' {
                if let Some(esc) = char_at(src, i) {
                    out.push(esc);
                    i += esc.len_utf8();
                }
            } else if c == q {
                in_quote = None;
            }
            continue;
        }
        // Block comment /* ... */
        if c == '/' && src.get(i..).is_some_and(|s| s.starts_with("/*")) {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            push_indent(&mut out, depth);
            let start = i;
            i += 2;
            if let Some(end_rel) = src[i..].find("*/") {
                i += end_rel + 2;
            } else {
                i = src.len();
            }
            out.push_str(&src[start..i]);
            out.push('\n');
            continue;
        }
        if c == '"' || c == '\'' {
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
                while out.ends_with(' ') || out.ends_with('\t') {
                    out.pop();
                }
                out.push_str(" {\n");
                depth += 1;
                push_indent(&mut out, depth);
            }
            '}' => {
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
            ';' if paren_depth == 0 => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(";\n");
                push_indent(&mut out, depth);
            }
            ',' if depth == 0 && paren_depth == 0 => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push_str(",\n");
                push_indent(&mut out, depth);
            }
            ':' if depth > 0 && paren_depth == 0 => {
                // Keep pseudo-selectors (`::before`, `:hover`) compact inside nested rules (e.g. `@media`).
                out.push(':');
                let next_is_colon = char_at(src, i + 1) == Some(':');
                if !next_is_colon && !css_colon_is_selector(src, i + 1) {
                    out.push(' ');
                }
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
        i += c.len_utf8();
    }

    Ok(out
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned())
}

/// Looks ahead from just after `:` to distinguish nested selectors (`a:hover { ... }`) from
/// property declarations (`color: red;`). Returns `true` when the next top-level delimiter is `{`.
fn css_colon_is_selector(src: &str, after_colon: usize) -> bool {
    let mut j = after_colon;
    let mut in_quote: Option<char> = None;
    let mut paren_depth = 0usize;
    while let Some(c) = char_at(src, j) {
        if let Some(q) = in_quote {
            j += c.len_utf8();
            if c == '\\' {
                if let Some(esc) = char_at(src, j) {
                    j += esc.len_utf8();
                }
            } else if c == q {
                in_quote = None;
            }
            continue;
        }
        if c == '/' && src.get(j..).is_some_and(|s| s.starts_with("/*")) {
            j += 2;
            if let Some(end_rel) = src[j..].find("*/") {
                j += end_rel + 2;
            } else {
                return false;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            j += 1;
            continue;
        }
        match c {
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            '{' if paren_depth == 0 => return true,
            ';' | '}' if paren_depth == 0 => return false,
            _ => {}
        }
        j += c.len_utf8();
    }
    false
}

fn minify_css(src: &str, cancel: &CancellationToken) -> ToolResult<String> {
    minify_stylesheet(src, false, cancel)
}

fn minify_scss(src: &str, cancel: &CancellationToken) -> ToolResult<String> {
    minify_stylesheet(src, true, cancel)
}

fn minify_stylesheet(
    src: &str,
    strip_line_comments: bool,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut in_quote: Option<char> = None;
    let mut paren_depth = 0usize;
    let mut steps = 0usize;

    while let Some(c) = char_at(src, i) {
        steps += 1;
        if steps.is_multiple_of(4096) {
            cancel.check()?;
        }

        if let Some(q) = in_quote {
            out.push(c);
            i += c.len_utf8();
            if c == '\\' {
                if let Some(esc) = char_at(src, i) {
                    out.push(esc);
                    i += esc.len_utf8();
                }
            } else if c == q {
                in_quote = None;
            }
            continue;
        }
        if c == '/' && src.get(i..).is_some_and(|s| s.starts_with("/*")) {
            i += 2;
            if let Some(end_rel) = src[i..].find("*/") {
                i += end_rel + 2;
            } else {
                i = src.len();
            }
            continue;
        }
        // SCSS `//` single-line comments (avoid stripping `https://` inside `url(...)`).
        if strip_line_comments
            && c == '/'
            && src.get(i..).is_some_and(|s| s.starts_with("//"))
            && !(paren_depth > 0 && out.ends_with(':'))
        {
            i += 2;
            while let Some(ch) = char_at(src, i) {
                if ch == '\n' || ch == '\r' {
                    break;
                }
                i += ch.len_utf8();
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            let prev = out.chars().last().unwrap_or(' ');
            let skip_after_prev = if paren_depth > 0 {
                matches!(prev, ' ' | '(' | ',')
            } else {
                matches!(
                    prev,
                    ' ' | '{' | '}' | ':' | ';' | ',' | '>' | '+' | '~' | '('
                )
            };
            if !skip_after_prev {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        let strip_before_c = if paren_depth > 0 {
            matches!(c, ',' | ')')
        } else {
            matches!(c, '{' | '}' | ':' | ';' | ',' | '>' | '+' | '~' | ')')
        };
        if strip_before_c && out.ends_with(' ') {
            out.pop();
        }
        if c == '}' && out.ends_with(';') {
            out.pop();
        }
        if c == '(' {
            paren_depth += 1;
        } else if c == ')' {
            paren_depth = paren_depth.saturating_sub(1);
        }
        out.push(c);
        i += c.len_utf8();
    }
    Ok(out.trim().to_owned())
}

/// Finds the byte offset of the closing `>` for an HTML tag starting at `start` (which points at `<`),
/// skipping over `>` characters inside single- or double-quoted attribute values.
/// Returns `None` if the tag is unclosed before EOF.
fn find_html_tag_end(src: &str, start: usize) -> Option<usize> {
    let rest = src.get(start..)?;
    if rest.starts_with("<!--") {
        let end = rest.get(4..)?.find("-->")?;
        return Some(start + 4 + end + 2);
    }
    let mut in_quote: Option<char> = None;
    for (rel, ch) in rest.char_indices().skip(1) {
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        } else if ch == '>' {
            return Some(start + rel);
        }
    }
    None
}

/// ASCII case-insensitive search for `needle` (which must be ASCII lowercase) inside `haystack`,
/// returning the byte offset in `haystack` without allocating a lowercased copy (and safe with multi-byte UTF-8).
fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return None;
    }
    for i in 0..=hb.len() - nb.len() {
        if hb[i..i + nb.len()]
            .iter()
            .zip(nb.iter())
            .all(|(&a, &b)| a.to_ascii_lowercase() == b)
            && haystack.is_char_boundary(i)
        {
            return Some(i);
        }
    }
    None
}

fn format_html(src: &str, indent_size: usize, cancel: &CancellationToken) -> ToolResult<String> {
    let mut out = String::with_capacity(src.len() + 64);
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut in_raw_tag: Option<String> = None;
    let mut steps = 0usize;

    while i < src.len() {
        steps += 1;
        if steps.is_multiple_of(2048) {
            cancel.check()?;
        }

        if let Some(ref raw_tag) = in_raw_tag {
            let close_needle = format!("</{raw_tag}");
            if let Some(pos) = find_ascii_case_insensitive(&src[i..], &close_needle) {
                out.push_str(&src[i..i + pos]);
                i += pos;
                in_raw_tag = None;
                continue;
            }
            out.push_str(&src[i..]);
            break;
        }

        if src[i..].starts_with('<') {
            let Some(end_abs) = find_html_tag_end(src, i) else {
                // Unclosed `<...` at EOF: emit remaining text safely without slicing panic.
                let tail = src[i..].trim();
                if !tail.is_empty() {
                    push_html_line(&mut out, depth, indent_size, tail);
                }
                break;
            };
            let tag = &src[i..=end_abs];
            let inner = tag.get(1..tag.len().saturating_sub(1)).unwrap_or("").trim();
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
                if !self_closing && !tag_name.is_empty() {
                    if matches!(tag_name.as_str(), "pre" | "script" | "style" | "textarea") {
                        in_raw_tag = Some(tag_name);
                    }
                    depth += 1;
                }
            }
            i = end_abs + 1;
        } else {
            let next_lt = src[i..].find('<').unwrap_or(src.len() - i);
            let text = src[i..i + next_lt].trim();
            if !text.is_empty() {
                push_html_line(&mut out, depth, indent_size, text);
            }
            i += next_lt;
        }
    }

    Ok(out.trim().to_owned())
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

fn minify_html(src: &str, cancel: &CancellationToken) -> ToolResult<String> {
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut in_raw_tag: Option<String> = None;
    let mut steps = 0usize;

    while i < src.len() {
        steps += 1;
        if steps.is_multiple_of(2048) {
            cancel.check()?;
        }

        if let Some(ref raw_tag) = in_raw_tag {
            let close_needle = format!("</{raw_tag}");
            if let Some(pos) = find_ascii_case_insensitive(&src[i..], &close_needle) {
                out.push_str(&src[i..i + pos]);
                i += pos;
                in_raw_tag = None;
                continue;
            }
            out.push_str(&src[i..]);
            break;
        }

        if src[i..].starts_with("<!--") {
            if let Some(end) = src[i + 4..].find("-->") {
                i = i + 4 + end + 3;
                continue;
            }
            break;
        }
        if src[i..].starts_with('<') {
            let Some(end_abs) = find_html_tag_end(src, i) else {
                // Unclosed `<` at EOF: preserve safely without slicing panic.
                out.push_str(src[i..].trim());
                break;
            };
            let tag = &src[i..=end_abs];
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
            let inner = tag.get(1..tag.len().saturating_sub(1)).unwrap_or("").trim();
            if !inner.starts_with('/') && !inner.starts_with('!') && !inner.starts_with('?') {
                let tag_name = inner
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let self_closing =
                    inner.ends_with('/') || HTML_VOID_ELEMENTS.contains(&tag_name.as_str());
                if !self_closing
                    && matches!(tag_name.as_str(), "pre" | "script" | "style" | "textarea")
                {
                    in_raw_tag = Some(tag_name);
                }
            }
            i = end_abs + 1;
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
    Ok(out)
}

// ---------------------------------------------------------------------------
// JavaScript lexer + formatter / minifier
// ---------------------------------------------------------------------------
//
// A small, dependency-free ECMAScript lexer that understands the constructs
// that trip up naive character scanners:
//   * single/double-quoted strings with escapes,
//   * template literals including nested `${ ... }` expressions (recursively,
//     with nested templates, strings, comments, and regex literals inside),
//   * regular-expression literals, disambiguated from division using the
//     previous significant token and bracket context,
//   * line/block comments (which may act as ASI line terminators) and `#!`
//     hashbang lines,
//   * numeric literals (hex/binary/octal, exponents, separators, BigInt `n`),
//   * Unicode identifiers.
//
// The formatter and minifier operate on the token stream, never on raw bytes,
// so braces/commas/semicolons inside strings, templates, regexes, or comments
// are never misread as structure. The minifier preserves semantic line breaks
// (Automatic Semicolon Insertion) by retaining a newline wherever joining
// tokens could change how the program parses.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JsKind {
    Ident,
    Number,
    Str,
    Template,
    Regex,
    Punct,
    LineComment,
    BlockComment,
    Shebang,
}

#[derive(Debug, Clone)]
struct JsToken {
    kind: JsKind,
    start: usize,
    end: usize,
    /// `true` when a line terminator appeared between the previous token and this one.
    line_break_before: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PrevSig {
    None,
    Ident(String),
    Punct(String),
    Other(JsKind),
}

fn char_at(src: &str, i: usize) -> Option<char> {
    src.get(i..).and_then(|s| s.chars().next())
}

fn is_line_term(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_js_ident_start(c: char) -> bool {
    c == '_' || c == '$' || c == '\\' || c.is_alphabetic()
}

fn is_js_ident_part(c: char) -> bool {
    c == '_' || c == '$' || c == '\\' || c.is_alphanumeric()
}

fn is_js_keyword(word: &str) -> bool {
    matches!(
        word,
        "await"
            | "break"
            | "case"
            | "catch"
            | "class"
            | "const"
            | "continue"
            | "debugger"
            | "default"
            | "delete"
            | "do"
            | "else"
            | "enum"
            | "export"
            | "extends"
            | "false"
            | "finally"
            | "for"
            | "function"
            | "if"
            | "import"
            | "in"
            | "instanceof"
            | "let"
            | "new"
            | "null"
            | "of"
            | "return"
            | "static"
            | "super"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "var"
            | "void"
            | "while"
            | "with"
            | "yield"
            | "as"
            | "from"
    )
}

/// Keywords after which an expression (hence a regex literal) may start.
fn keyword_allows_regex(word: &str) -> bool {
    matches!(
        word,
        "return"
            | "typeof"
            | "instanceof"
            | "in"
            | "of"
            | "new"
            | "delete"
            | "void"
            | "throw"
            | "case"
            | "do"
            | "else"
            | "yield"
            | "await"
            | "extends"
    )
}

/// Multi-character punctuators, longest first.
const JS_PUNCTS: &[&str] = &[
    ">>>=", "...", "===", "!==", ">>>", "**=", "<<=", ">>=", "&&=", "||=", "??=", "=>", "==", "!=",
    "<=", ">=", "&&", "||", "??", "?.", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
    "**", "<<", ">>",
];

/// Scans a quoted string literal starting at `start`; returns the end offset
/// (after the closing quote, or at a line terminator/EOF for unterminated strings).
fn scan_js_string(src: &str, start: usize) -> usize {
    let quote = match char_at(src, start) {
        Some(q) => q,
        None => return start + 1,
    };
    let mut i = start + quote.len_utf8();
    while let Some(ch) = char_at(src, i) {
        if ch == '\\' {
            i += 1;
            if let Some(esc) = char_at(src, i) {
                i += esc.len_utf8();
            }
            continue;
        }
        i += ch.len_utf8();
        if ch == quote || is_line_term(ch) {
            break;
        }
    }
    i
}

/// Scans a regex literal starting at `start` (which points at `/`).
/// Returns `None` if no closing `/` is found on the same line.
fn scan_js_regex(src: &str, start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut in_class = false;
    while let Some(ch) = char_at(src, i) {
        if is_line_term(ch) {
            return None;
        }
        match ch {
            '\\' => {
                i += 1;
                let esc = char_at(src, i)?;
                if is_line_term(esc) {
                    return None;
                }
                i += esc.len_utf8();
            }
            '[' => {
                in_class = true;
                i += 1;
            }
            ']' => {
                in_class = false;
                i += 1;
            }
            '/' if !in_class => {
                i += 1;
                while let Some(flag) = char_at(src, i) {
                    if flag.is_ascii_alphabetic() {
                        i += 1;
                    } else {
                        break;
                    }
                }
                return Some(i);
            }
            _ => i += ch.len_utf8(),
        }
    }
    None
}

/// Scans a template literal starting at `start` (which points at the opening
/// backtick), including any nested `${ ... }` expressions. Returns the end
/// offset after the closing backtick, or EOF for unterminated templates.
fn scan_js_template(src: &str, start: usize) -> usize {
    let mut i = start + 1;
    while let Some(ch) = char_at(src, i) {
        match ch {
            '\\' => {
                i += 1;
                if let Some(esc) = char_at(src, i) {
                    i += esc.len_utf8();
                }
            }
            '`' => return i + 1,
            '$' if src.get(i + 1..).is_some_and(|s| s.starts_with('{')) => {
                i = scan_js_template_expr(src, i + 2);
            }
            _ => i += ch.len_utf8(),
        }
    }
    i
}

/// Scans the expression inside a template's `${ ... }` up to and including the
/// matching `}`. Handles nested braces, strings, nested templates, comments and
/// regex literals so that their braces do not confuse the depth counter.
fn scan_js_template_expr(src: &str, start: usize) -> usize {
    let mut i = start;
    let mut depth = 1usize;
    let mut regex_allowed = true;
    while let Some(c) = char_at(src, i) {
        if c.is_whitespace() || c == '\u{FEFF}' {
            i += c.len_utf8();
            continue;
        }
        if src.get(i..).is_some_and(|s| s.starts_with("//")) {
            i += 2;
            while let Some(ch) = char_at(src, i) {
                if is_line_term(ch) {
                    break;
                }
                i += ch.len_utf8();
            }
            continue;
        }
        if src.get(i..).is_some_and(|s| s.starts_with("/*")) {
            i += 2;
            while i < src.len() {
                if src.get(i..).is_some_and(|s| s.starts_with("*/")) {
                    i += 2;
                    break;
                }
                i += char_at(src, i).map_or(1, char::len_utf8);
            }
            continue;
        }
        if c == '"' || c == '\'' {
            i = scan_js_string(src, i);
            regex_allowed = false;
            continue;
        }
        if c == '`' {
            i = scan_js_template(src, i);
            regex_allowed = false;
            continue;
        }
        if c == '/' && regex_allowed {
            if let Some(end) = scan_js_regex(src, i) {
                i = end;
                regex_allowed = false;
                continue;
            }
        }
        if is_js_ident_start(c) {
            let begin = i;
            i += c.len_utf8();
            while let Some(ch) = char_at(src, i) {
                if is_js_ident_part(ch) {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            regex_allowed = keyword_allows_regex(&src[begin..i]);
            continue;
        }
        if c.is_ascii_digit() {
            i += 1;
            while let Some(ch) = char_at(src, i) {
                let is_part = ch.is_ascii_alphanumeric()
                    || ch == '_'
                    || (ch == '.' && !src.get(i + 1..).is_some_and(|s| s.starts_with('.')));
                if !is_part {
                    break;
                }
                i += 1;
            }
            regex_allowed = false;
            continue;
        }
        if src
            .get(i..)
            .is_some_and(|s| s.starts_with("++") || s.starts_with("--"))
        {
            i += 2;
            regex_allowed = false;
            continue;
        }
        match c {
            '{' => {
                depth += 1;
                i += 1;
                regex_allowed = true;
            }
            '}' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return i;
                }
                regex_allowed = true;
            }
            ')' | ']' => {
                i += 1;
                regex_allowed = false;
            }
            _ => {
                i += c.len_utf8();
                regex_allowed = true;
            }
        }
    }
    i
}

fn classify_brace(prev: &PrevSig) -> bool {
    // Returns `true` when `{` opens a block (not an object literal).
    match prev {
        PrevSig::None => true,
        PrevSig::Ident(word) => !matches!(
            word.as_str(),
            "return"
                | "yield"
                | "await"
                | "typeof"
                | "in"
                | "of"
                | "new"
                | "delete"
                | "void"
                | "throw"
                | "case"
        ),
        PrevSig::Punct(p) => matches!(p.as_str(), ")" | "=>" | ";" | "{" | "}"),
        PrevSig::Other(_) => false,
    }
}

fn push_js_token(
    tokens: &mut Vec<JsToken>,
    kind: JsKind,
    start: usize,
    end: usize,
    pending_line_break: &mut bool,
) {
    tokens.push(JsToken {
        kind,
        start,
        end,
        line_break_before: *pending_line_break,
    });
    *pending_line_break = false;
}

fn lex_js(src: &str, cancel: &CancellationToken) -> ToolResult<Vec<JsToken>> {
    let mut tokens: Vec<JsToken> = Vec::new();
    let mut i = 0usize;
    let mut pending_line_break = false;
    let mut regex_allowed = true;
    let mut paren_stack: Vec<bool> = Vec::new(); // true = control-flow head `if (...)`
    let mut brace_stack: Vec<bool> = Vec::new(); // true = block, false = object literal
    let mut prev = PrevSig::None;
    let mut steps = 0usize;

    while let Some(c) = char_at(src, i) {
        steps += 1;
        if steps.is_multiple_of(4096) {
            cancel.check()?;
        }
        if c.is_whitespace() || c == '\u{FEFF}' {
            if is_line_term(c) {
                pending_line_break = true;
            }
            i += c.len_utf8();
            continue;
        }

        // Hashbang line (only valid at the very start of the source).
        if c == '#' && i == 0 && src.starts_with("#!") {
            let start = i;
            while let Some(ch) = char_at(src, i) {
                if is_line_term(ch) {
                    break;
                }
                i += ch.len_utf8();
            }
            push_js_token(
                &mut tokens,
                JsKind::Shebang,
                start,
                i,
                &mut pending_line_break,
            );
            continue;
        }

        // Comments take precedence over regex literals (`//` is never an empty regex).
        if c == '/' {
            if src.get(i..).is_some_and(|s| s.starts_with("//")) {
                let start = i;
                i += 2;
                while let Some(ch) = char_at(src, i) {
                    if is_line_term(ch) {
                        break;
                    }
                    i += ch.len_utf8();
                }
                push_js_token(
                    &mut tokens,
                    JsKind::LineComment,
                    start,
                    i,
                    &mut pending_line_break,
                );
                continue;
            }
            if src.get(i..).is_some_and(|s| s.starts_with("/*")) {
                let start = i;
                let mut has_line_break = false;
                i += 2;
                while i < src.len() {
                    if src.get(i..).is_some_and(|s| s.starts_with("*/")) {
                        i += 2;
                        break;
                    }
                    let ch = char_at(src, i).unwrap_or('\0');
                    if is_line_term(ch) {
                        // A multi-line block comment counts as a line terminator for ASI.
                        has_line_break = true;
                    }
                    i += ch.len_utf8();
                }
                push_js_token(
                    &mut tokens,
                    JsKind::BlockComment,
                    start,
                    i,
                    &mut pending_line_break,
                );
                if has_line_break {
                    pending_line_break = true;
                }
                continue;
            }
        }

        // Regex literal (only when the grammar expects an expression).
        if c == '/' && regex_allowed {
            if let Some(end) = scan_js_regex(src, i) {
                let start = i;
                i = end;
                push_js_token(
                    &mut tokens,
                    JsKind::Regex,
                    start,
                    i,
                    &mut pending_line_break,
                );
                regex_allowed = false;
                prev = PrevSig::Other(JsKind::Regex);
                continue;
            }
        }

        // String literal.
        if c == '"' || c == '\'' {
            let start = i;
            i = scan_js_string(src, i);
            push_js_token(&mut tokens, JsKind::Str, start, i, &mut pending_line_break);
            regex_allowed = false;
            prev = PrevSig::Other(JsKind::Str);
            continue;
        }

        // Template literal (may contain nested templates/expressions).
        if c == '`' {
            let start = i;
            i = scan_js_template(src, i);
            push_js_token(
                &mut tokens,
                JsKind::Template,
                start,
                i,
                &mut pending_line_break,
            );
            regex_allowed = false;
            prev = PrevSig::Other(JsKind::Template);
            continue;
        }

        // Numeric literal.
        if c.is_ascii_digit()
            || (c == '.'
                && src
                    .get(i + 1..)
                    .and_then(|s| s.chars().next())
                    .is_some_and(|d| d.is_ascii_digit()))
        {
            let start = i;
            i += c.len_utf8();
            while let Some(ch) = char_at(src, i) {
                let is_part = ch.is_ascii_alphanumeric()
                    || ch == '_'
                    || (ch == '.' && !src.get(i + 1..).is_some_and(|s| s.starts_with('.')));
                if !is_part {
                    break;
                }
                i += 1;
            }
            push_js_token(
                &mut tokens,
                JsKind::Number,
                start,
                i,
                &mut pending_line_break,
            );
            regex_allowed = false;
            prev = PrevSig::Other(JsKind::Number);
            continue;
        }

        // Identifier or keyword.
        if is_js_ident_start(c) {
            let start = i;
            i += c.len_utf8();
            while let Some(ch) = char_at(src, i) {
                if is_js_ident_part(ch) {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            let word = &src[start..i];
            push_js_token(
                &mut tokens,
                JsKind::Ident,
                start,
                i,
                &mut pending_line_break,
            );
            regex_allowed = keyword_allows_regex(word);
            prev = PrevSig::Ident(word.to_owned());
            continue;
        }

        // Punctuator (longest match).
        let start = i;
        let mut matched: Option<usize> = None;
        for p in JS_PUNCTS {
            if !src.get(i..).is_some_and(|s| s.starts_with(p)) {
                continue;
            }
            // `?.` followed by a decimal digit is actually `?` then a number (`.5`).
            if *p == "?."
                && src
                    .get(i + 2..)
                    .and_then(|s| s.chars().next())
                    .is_some_and(|d| d.is_ascii_digit())
            {
                continue;
            }
            matched = Some(p.len());
            break;
        }
        let plen = matched.unwrap_or_else(|| c.len_utf8());
        i = (start + plen).min(src.len());
        let text = &src[start..i];
        push_js_token(
            &mut tokens,
            JsKind::Punct,
            start,
            i,
            &mut pending_line_break,
        );

        match text {
            "(" => {
                let control = matches!(
                    &prev,
                    PrevSig::Ident(word) if matches!(word.as_str(), "if" | "while" | "for" | "with" | "switch" | "catch")
                );
                paren_stack.push(control);
                regex_allowed = true;
            }
            ")" => {
                regex_allowed = paren_stack.pop().unwrap_or(false);
            }
            "{" => {
                brace_stack.push(classify_brace(&prev));
                regex_allowed = true;
            }
            "}" => {
                regex_allowed = brace_stack.pop().unwrap_or(true);
            }
            "]" | "++" | "--" => regex_allowed = false,
            _ => regex_allowed = true,
        }
        prev = PrevSig::Punct(text.to_owned());
    }

    Ok(tokens)
}

fn token_text<'a>(src: &'a str, tok: &JsToken) -> &'a str {
    &src[tok.start..tok.end]
}

fn trim_trailing_spaces(out: &mut String) {
    while out.ends_with(' ') || out.ends_with('\t') {
        out.pop();
    }
}

fn push_js_indent(out: &mut String, depth: usize, indent_size: usize) {
    for _ in 0..depth * indent_size {
        out.push(' ');
    }
}

fn needs_pretty_space(prev: Option<&JsToken>, tok: &JsToken, src: &str) -> bool {
    let Some(prev) = prev else {
        return false;
    };
    let prev_text = token_text(src, prev);
    let tok_text = token_text(src, tok);

    // Comments/Shebang already handle their own trailing newline + indentation.
    if matches!(
        prev.kind,
        JsKind::LineComment | JsKind::BlockComment | JsKind::Shebang
    ) {
        return false;
    }
    // Never split two parts of a member access / optional chain.
    if matches!(tok_text, ")" | "]" | "," | ";" | "." | "?.") {
        return false;
    }
    if matches!(prev_text, "(" | "[" | "." | "?." | "!" | "~") {
        return false;
    }
    // Call arguments and computed member access attach directly to a callee/object:
    // `foo(1)`, `arr[0]`, but keep `if (x)`, `return (x)`, `typeof (x)`.
    if prev.kind == JsKind::Ident && !is_js_keyword(prev_text) && matches!(tok_text, "(" | "[") {
        return false;
    }
    // Postfix `i++` / `i--` attach directly to their operand.
    if matches!(tok_text, "++" | "--")
        && matches!(
            prev.kind,
            JsKind::Ident | JsKind::Number | JsKind::Str | JsKind::Regex
        )
    {
        return false;
    }
    true
}

fn format_js(src: &str, indent_size: usize, cancel: &CancellationToken) -> ToolResult<String> {
    let tokens = lex_js(src, cancel)?;
    let mut out = String::with_capacity(src.len() + 64);
    let mut depth = 0usize;
    let mut paren_depth = 0usize;
    let mut prev: Option<&JsToken> = None;

    for (idx, tok) in tokens.iter().enumerate() {
        if idx.is_multiple_of(4096) {
            cancel.check()?;
        }
        let text = token_text(src, tok);
        match tok.kind {
            JsKind::Shebang => {
                out.push_str(text);
                out.push('\n');
                prev = Some(tok);
                continue;
            }
            JsKind::LineComment => {
                if !out.is_empty() && !out.ends_with('\n') && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(text);
                out.push('\n');
                push_js_indent(&mut out, depth, indent_size);
                prev = Some(tok);
                continue;
            }
            JsKind::BlockComment => {
                if !out.is_empty() && !out.ends_with('\n') && !out.ends_with(' ') {
                    out.push(' ');
                }
                out.push_str(text);
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                push_js_indent(&mut out, depth, indent_size);
                prev = Some(tok);
                continue;
            }
            JsKind::Punct => match text {
                "(" => {
                    paren_depth += 1;
                    if !out.is_empty()
                        && !out.ends_with('\n')
                        && !out.ends_with(' ')
                        && needs_pretty_space(prev, tok, src)
                    {
                        out.push(' ');
                    }
                    out.push('(');
                    prev = Some(tok);
                    continue;
                }
                ")" => {
                    paren_depth = paren_depth.saturating_sub(1);
                    trim_trailing_spaces(&mut out);
                    out.push(')');
                    prev = Some(tok);
                    continue;
                }
                "{" => {
                    trim_trailing_spaces(&mut out);
                    let need_space = !out.is_empty()
                        && !out.ends_with('\n')
                        && !out.ends_with('(')
                        && !out.ends_with('[')
                        && !out.ends_with(' ');
                    if need_space {
                        out.push(' ');
                    }
                    out.push_str("{\n");
                    depth += 1;
                    push_js_indent(&mut out, depth, indent_size);
                    prev = Some(tok);
                    continue;
                }
                "}" => {
                    trim_trailing_spaces(&mut out);
                    while out.ends_with('\n') {
                        out.pop();
                    }
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    depth = depth.saturating_sub(1);
                    push_js_indent(&mut out, depth, indent_size);
                    out.push('}');
                    let next_text = tokens.get(idx + 1).map(|t| token_text(src, t));
                    if !matches!(
                        next_text,
                        Some(";" | "," | ")" | "." | "]" | "(" | "[" | "?.")
                    ) {
                        out.push('\n');
                        push_js_indent(&mut out, depth, indent_size);
                    }
                    prev = Some(tok);
                    continue;
                }
                ";" if paren_depth == 0 => {
                    trim_trailing_spaces(&mut out);
                    out.push_str(";\n");
                    push_js_indent(&mut out, depth, indent_size);
                    prev = Some(tok);
                    continue;
                }
                "," if paren_depth == 0 && depth > 0 => {
                    trim_trailing_spaces(&mut out);
                    out.push_str(",\n");
                    push_js_indent(&mut out, depth, indent_size);
                    prev = Some(tok);
                    continue;
                }
                _ => {}
            },
            _ => {}
        }
        if !out.is_empty()
            && !out.ends_with('\n')
            && !out.ends_with(' ')
            && needs_pretty_space(prev, tok, src)
        {
            out.push(' ');
        }
        out.push_str(text);
        prev = Some(tok);
    }

    Ok(out
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
}

fn is_continuation_operator(text: &str) -> bool {
    matches!(
        text,
        "(" | "["
            | "."
            | "?."
            | ","
            | "?"
            | ":"
            | "="
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "**="
            | "<<="
            | ">>="
            | ">>>="
            | "&="
            | "|="
            | "^="
            | "&&="
            | "||="
            | "??="
            | "+"
            | "-"
            | "*"
            | "/"
            | "%"
            | "**"
            | "=="
            | "!="
            | "==="
            | "!=="
            | "<"
            | ">"
            | "<="
            | ">="
            | "&&"
            | "||"
            | "??"
            | "&"
            | "|"
            | "^"
            | "<<"
            | ">>"
            | ">>>"
    )
}

/// Decides whether a source line break between `prev` and `tok` can be removed
/// without changing the program's meaning (Automatic Semicolon Insertion).
fn can_drop_line_break(prev: &JsToken, tok: &JsToken, src: &str) -> bool {
    let prev_text = token_text(src, prev);
    let tok_text = token_text(src, tok);

    // Restricted productions: a line terminator after these keywords is
    // semantically significant (`return\nx` is `return; x`).
    if prev.kind == JsKind::Ident
        && matches!(
            prev_text,
            "return" | "throw" | "break" | "continue" | "yield" | "async" | "debugger"
        )
    {
        return false;
    }
    // No line terminator is allowed before postfix `++`/`--`; keep it.
    if matches!(tok_text, "++" | "--") {
        return false;
    }
    // If `prev` cannot end an expression/statement, ASI cannot happen here.
    if prev.kind == JsKind::Punct && !matches!(prev_text, ")" | "]" | "}" | "++" | "--") {
        return true;
    }
    // If the next token can only continue the current expression, the line break
    // would not trigger ASI in the first place, so joining is semantics-preserving.
    if is_continuation_operator(tok_text) || tok.kind == JsKind::Template {
        return true;
    }
    false
}

fn minify_needs_space(prev: &JsToken, tok: &JsToken, src: &str) -> bool {
    let prev_text = token_text(src, prev);
    let tok_text = token_text(src, tok);
    let (Some(a), Some(b)) = (prev_text.chars().last(), tok_text.chars().next()) else {
        return false;
    };
    // Two word characters would merge into a single identifier/keyword/number.
    if is_js_ident_part(a) && is_js_ident_part(b) {
        return true;
    }
    // `+ +` vs `++`, `- -` vs `--`.
    if (a == '+' && b == '+') || (a == '-' && b == '-') {
        return true;
    }
    // `/ /` or `/ *` would start a comment.
    if a == '/' && (b == '/' || b == '*') {
        return true;
    }
    // A regex literal followed by `/` or `*` would create a comment.
    if prev.kind == JsKind::Regex && matches!(b, '/' | '*') {
        return true;
    }
    // `1.toString()` is invalid; keep the dot separated from a numeric literal.
    if prev.kind == JsKind::Number && b == '.' {
        return true;
    }
    // `?.5` must stay `? .5` (optional chaining punctuation excludes digits).
    if prev_text == "?" && b == '.' {
        return true;
    }
    // Keep a space between a regex-allowing keyword and a regex literal for clarity:
    // `return /re/` rather than `return/re/`.
    if prev.kind == JsKind::Ident && tok.kind == JsKind::Regex && keyword_allows_regex(prev_text) {
        return true;
    }
    false
}

fn minify_js(src: &str, cancel: &CancellationToken) -> ToolResult<String> {
    let tokens = lex_js(src, cancel)?;
    let mut out = String::with_capacity(src.len());

    let mut sig: Vec<JsToken> = Vec::with_capacity(tokens.len());
    let mut carry_line_break = false;
    for mut tok in tokens {
        match tok.kind {
            JsKind::Shebang => {
                out.push_str(token_text(src, &tok));
                out.push('\n');
            }
            JsKind::LineComment => {
                // Code cannot follow on the same line, so any following token
                // effectively sits after a line terminator.
                carry_line_break = true;
            }
            JsKind::BlockComment => {
                if token_text(src, &tok).chars().any(is_line_term) {
                    carry_line_break = true;
                }
            }
            _ => {
                if carry_line_break {
                    tok.line_break_before = true;
                    carry_line_break = false;
                }
                sig.push(tok);
            }
        }
    }

    let mut prev: Option<&JsToken> = None;
    for (idx, tok) in sig.iter().enumerate() {
        if idx.is_multiple_of(4096) {
            cancel.check()?;
        }
        if let Some(prev_tok) = prev {
            if tok.line_break_before && !can_drop_line_break(prev_tok, tok, src) {
                out.push('\n');
            } else if minify_needs_space(prev_tok, tok, src) {
                out.push(' ');
            }
        }
        out.push_str(token_text(src, tok));
        prev = Some(tok);
    }
    Ok(out.trim().to_owned())
}
