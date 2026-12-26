//! Structural syntax-aware code comparison tool.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use imara_diff::{Algorithm, Diff, InternedInput};
use oxc_span::SourceType;
use proc_macro2::{TokenStream, TokenTree};
use serde_json::json;
use std::fmt::Write;
use std::ops::Range;

/// Compares source code structurally across Rust, JS/TS/TSX, JSON, Python, and Go.
pub struct CodeDiffTool;

impl Tool for CodeDiffTool {
    fn id(&self) -> &'static str {
        "code-diff"
    }
    fn name(&self) -> &'static str {
        "Structural Code Diff"
    }
    fn summary(&self) -> &'static str {
        "Compare syntax and locate changes in Rust, JavaScript, TypeScript, TSX, JSON, Python and Go"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }
    fn keywords(&self) -> &'static [&'static str] {
        &[
            "ast",
            "syntax",
            "structural",
            "code",
            "compare",
            "diff",
            "rust",
            "typescript",
            "python",
            "go",
        ]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "language",
                "Language",
                "Language to parse",
                vec![
                    "rust",
                    "javascript",
                    "typescript",
                    "tsx",
                    "json",
                    "python",
                    "go",
                ],
                "rust",
            ),
            OptionSpec::bool_opt(
                "ignore_comments",
                "Ignore Comments",
                "Exclude comments from matching",
                true,
            ),
            OptionSpec::select_opt(
                "fallback",
                "Parse Failure",
                "Use a line diff or report the parser error",
                vec!["error", "text"],
                "error",
            ),
            OptionSpec::int_opt(
                "max_nodes",
                "Node Limit",
                "Maximum combined number of syntax fragments",
                50000,
                Some(1),
                Some(200000),
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "List changes or emit source ranges as JSON",
                vec!["report", "json"],
                "report",
            ),
        ]
    }
    fn is_two_pane(&self) -> bool {
        true
    }
    fn supports_change_jump(&self) -> bool {
        true
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("fn f(){g(1);}", "fn f() { g(2); }"))
    }
    fn syntax_languages(&self, o: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        let language = match o.get_str("language", "rust") {
            "typescript" | "tsx" => "typescript",
            "javascript" => "javascript",
            "json" => "json",
            "python" => "python",
            "go" => "go",
            _ => "rust",
        };
        (Some(language), None)
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (left, right) = crate::tools::util::extract_pair(input)?;
        let language = options.get_str("language", "rust");
        let ignore = options.get_bool("ignore_comments", true);
        let budget = options.get_i64("max_nodes", 50000).clamp(1, 200000) as usize;
        if left.len() + right.len() > 4 * 1024 * 1024 {
            return Err(invalid("Code comparison exceeds 4 MiB"));
        }
        let parse = |text: &str| parse_fragments(text, language, ignore, budget, cancel);
        let (before, after) = match parse(&left).and_then(|a| Ok((a, parse(&right)?))) {
            Ok(nodes) => nodes,
            Err(ToolError::InvalidInput(e)) if options.get_str("fallback", "error") == "text" => {
                let mut out =
                    super::diff::TextDiffTool.execute(input, &ToolOptions::new(), cancel)?;
                if let Some(data) = out.structured.as_mut() {
                    data["fallback"] = json!(e);
                }
                out.text = format!("Text fallback: {e}\n{}", out.text);
                return Ok(out);
            }
            Err(e) => return Err(e),
        };
        if before.len() + after.len() > budget {
            return Err(ToolError::Execution(
                "Code comparison exceeds max_nodes".into(),
            ));
        }
        let mut tokens = InternedInput::default();
        tokens.update_before(before.iter().map(|r| &left[r.clone()]));
        tokens.update_after(after.iter().map(|r| &right[r.clone()]));
        cancel.check()?;
        let diff = Diff::compute(Algorithm::Myers, &tokens);
        let mut changes = Vec::new();
        let mut report = String::new();
        for hunk in diff.hunks() {
            cancel.check()?;
            let a = source_range(&before, hunk.before, left.len());
            let b = source_range(&after, hunk.after, right.len());
            let kind = if a.is_empty() {
                "added"
            } else if b.is_empty() {
                "removed"
            } else {
                "modified"
            };
            let _ = writeln!(
                report,
                "@{} → {}  {kind}  {:?} → {:?}",
                a.start,
                b.start,
                &left[a.clone()],
                &right[b.clone()]
            );
            changes.push(json!({"kind":kind,"left":{"start":a.start,"end":a.end,"text":left[a]},"right":{"start":b.start,"end":b.end,"text":right[b]}}));
        }
        if changes.is_empty() {
            report.push_str("No syntax changes");
        }
        let data = json!({"language":language,"equal":changes.is_empty(),"total_changes":changes.len(),"changes":changes});
        if options.get_str("output", "") == "json" {
            report = serde_json::to_string_pretty(&data).map_err(invalid)?;
        }
        Ok(ToolOutput::with_structured(report, data))
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
fn source_range(nodes: &[Range<usize>], indices: Range<u32>, len: usize) -> Range<usize> {
    let start = nodes.get(indices.start as usize).map_or(len, |r| r.start);
    let end = if indices.is_empty() {
        start
    } else {
        nodes[indices.end as usize - 1].end
    };
    start..end
}

fn parse_fragments(
    source: &str,
    language: &str,
    ignore: bool,
    budget: usize,
    cancel: &CancellationToken,
) -> ToolResult<Vec<Range<usize>>> {
    let mut spans = Vec::new();
    if language == "rust" {
        syn::parse_file(source).map_err(invalid)?;
        rust_tokens(source.parse().map_err(invalid)?, &mut spans);
    } else if language == "python" {
        collect_python_tokens(source, cancel, &mut spans)?;
    } else if language == "go" {
        collect_go_tokens(source, cancel, &mut spans)?;
    } else {
        let wrapped;
        let (text, mode, offset) = match language {
            "json" => {
                serde_json::from_str::<serde::de::IgnoredAny>(source).map_err(invalid)?;
                wrapped = format!("({source})");
                (wrapped.as_str(), SourceType::mjs(), 1)
            }
            "typescript" => (source, SourceType::ts(), 0),
            "tsx" => (source, SourceType::tsx(), 0),
            _ => (source, SourceType::mjs(), 0),
        };
        let alloc = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&alloc, text, mode).parse();
        if let Some(error) = parsed.errors.first() {
            return Err(invalid(error));
        }
        let mut comment_ranges: Vec<Range<usize>> =
            Vec::with_capacity(parsed.program.comments.len());
        for comment in &parsed.program.comments {
            let start = (comment.span.start as usize).saturating_sub(offset);
            let end = (comment.span.end as usize).saturating_sub(offset);
            if start <= end && end <= source.len() {
                comment_ranges.push(start..end);
                spans.push((start..end, true));
            }
        }
        comment_ranges.sort_unstable_by_key(|r| r.start);
        let is_jsx = matches!(language, "tsx" | "jsx");
        collect_js_leaves(source, &comment_ranges, is_jsx, cancel, &mut spans)?;
    }
    spans.sort_unstable_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let mut result = Vec::new();
    let mut pos = 0;
    for (range, comment) in spans
        .into_iter()
        .chain(std::iter::once((source.len()..source.len(), false)))
    {
        cancel.check()?;
        if range.start < pos || source.get(range.clone()).is_none() {
            continue;
        }
        let gap = &source[pos..range.start];
        // Rust token streams omit comments. JS operators live between AST leaves.
        if language == "rust" {
            if !ignore && !gap.trim().is_empty() {
                push_rust_gap_comments(gap, pos, &mut result);
            }
        } else {
            let mut chars = gap.char_indices().peekable();
            while let Some((i, c)) = chars.next() {
                if c.is_whitespace() {
                    continue;
                }
                let start = pos + i;
                let mut end = start + c.len_utf8();
                if c.is_alphanumeric() || c == '_' || c == '$' {
                    while let Some(&(next_i, next_c)) = chars.peek() {
                        if next_c.is_alphanumeric() || next_c == '_' || next_c == '$' {
                            end = pos + next_i + next_c.len_utf8();
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
                result.push(start..end);
            }
        }
        pos = range.end;
        if !range.is_empty() && !(ignore && comment) {
            result.push(range);
        }
        if result.len() > budget {
            return Err(ToolError::Execution(
                "Code comparison exceeds max_nodes".into(),
            ));
        }
    }
    Ok(result)
}

fn push_rust_gap_comments(gap: &str, pos: usize, out: &mut Vec<Range<usize>>) {
    let bytes = gap.as_bytes();
    let mut i = 0;
    while i < gap.len() {
        let rest = &gap[i..];
        if let Some(ch) = rest.chars().next() {
            if ch.is_whitespace() {
                i += ch.len_utf8();
                continue;
            }
        } else {
            break;
        }
        if rest.starts_with("//") {
            let end = rest.find(['\r', '\n']).map_or(gap.len(), |len| i + len);
            out.push(pos + i..pos + end);
            i = end;
        } else if rest.starts_with("/*") {
            let mut depth = 1usize;
            let mut j = i + 2;
            while j < bytes.len() && depth > 0 {
                if bytes[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if bytes[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            out.push(pos + i..pos + j);
            i = j;
        } else {
            let len = rest.find(char::is_whitespace).unwrap_or(rest.len());
            out.push(pos + i..pos + i + len);
            i += len;
        }
    }
}

fn rust_tokens(stream: TokenStream, out: &mut Vec<(Range<usize>, bool)>) {
    for token in stream {
        if let TokenTree::Group(group) = token {
            out.push((group.span_open().byte_range(), false));
            rust_tokens(group.stream(), out);
            out.push((group.span_close().byte_range(), false));
        } else {
            out.push((token.span().byte_range(), false));
        }
    }
}

fn char_at(src: &str, idx: usize) -> Option<char> {
    src.get(idx..).and_then(|s| s.chars().next())
}

fn is_js_ident_start(c: char) -> bool {
    c == '_' || c == '$' || c.is_alphabetic()
}

fn is_js_ident_part(c: char) -> bool {
    c == '_' || c == '$' || c.is_alphanumeric()
}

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

fn scan_string_literal(src: &str, start: usize) -> Option<usize> {
    let quote = char_at(src, start)?;
    let mut i = start + quote.len_utf8();
    while let Some(c) = char_at(src, i) {
        if c == '\\' {
            i += 1;
            if let Some(esc) = char_at(src, i) {
                i += esc.len_utf8();
            }
            continue;
        }
        if matches!(c, '\n' | '\r') {
            return None;
        }
        i += c.len_utf8();
        if c == quote {
            return Some(i);
        }
    }
    None
}

fn scan_regex_literal(src: &str, start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut in_class = false;
    while let Some(c) = char_at(src, i) {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            return None;
        }
        match c {
            '\\' => {
                i += 1;
                let esc = char_at(src, i)?;
                if matches!(esc, '\n' | '\r') {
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
            _ => i += c.len_utf8(),
        }
    }
    None
}

fn scan_number_literal(src: &str, start: usize) -> usize {
    let mut i = start;
    if let Some(c) = char_at(src, i) {
        i += c.len_utf8();
    }
    while let Some(c) = char_at(src, i) {
        if c.is_ascii_alphanumeric() || c == '_' {
            let is_exp = matches!(c, 'e' | 'E')
                && !src[start..i].starts_with("0x")
                && !src[start..i].starts_with("0X");
            i += 1;
            if is_exp {
                if let Some(sign @ ('+' | '-')) = char_at(src, i) {
                    i += sign.len_utf8();
                }
            }
        } else if c == '.' && !src.get(i + 1..).is_some_and(|s| s.starts_with('.')) {
            i += 1;
        } else {
            break;
        }
    }
    i
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JsxCtx {
    OpenTag,
    Children,
    Expr { brace_depth: usize },
}

fn looks_like_jsx_open_tag(src: &str, lt_pos: usize) -> bool {
    let mut i = lt_pos + 1;
    let Some(first) = char_at(src, i) else {
        return false;
    };
    if !is_js_ident_start(first) {
        return false;
    }
    i += first.len_utf8();
    while let Some(c) = char_at(src, i) {
        if is_js_ident_part(c) || c == '.' || c == '-' || c == ':' {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    while let Some(c) = char_at(src, i) {
        if c.is_whitespace() {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    let rest = src.get(i..).unwrap_or("");
    if rest.starts_with(',') {
        return false;
    }
    if let Some(after_extends) = rest.strip_prefix("extends") {
        if after_extends
            .chars()
            .next()
            .is_some_and(|c| !is_js_ident_part(c))
        {
            return false;
        }
    }
    true
}

/// Directly scans validated JS/TS/TSX/JSON source into leaf token spans (strings, templates,
/// regexes, numbers, and identifiers) without serializing the AST through ESTree JSON.
fn collect_js_leaves(
    src: &str,
    comments: &[Range<usize>],
    is_jsx: bool,
    cancel: &CancellationToken,
    out: &mut Vec<(Range<usize>, bool)>,
) -> ToolResult<()> {
    let mut comment_idx = 0usize;
    let mut i = 0usize;
    let mut regex_allowed = true;
    let mut prev_word: Option<&str> = None;
    let mut paren_stack: Vec<bool> = Vec::new();
    let mut template_braces: Vec<usize> = Vec::new();
    let mut jsx_stack: Vec<JsxCtx> = Vec::new();
    let mut steps = 0usize;

    while i < src.len() {
        steps += 1;
        if steps.is_multiple_of(4096) {
            cancel.check()?;
        }

        // Skip any oxc-identified comment span at or before `i`.
        while comment_idx < comments.len() && comments[comment_idx].end <= i {
            comment_idx += 1;
        }
        if comment_idx < comments.len() && comments[comment_idx].start <= i {
            i = comments[comment_idx].end;
            comment_idx += 1;
            continue;
        }

        let Some(c) = char_at(src, i) else {
            break;
        };
        if c.is_whitespace() || c == '\u{FEFF}' {
            i += c.len_utf8();
            continue;
        }

        // Inside JSX element children (`>...<`), apostrophes and quotes are plain text.
        if is_jsx && jsx_stack.last() == Some(&JsxCtx::Children) {
            if src.get(i..).is_some_and(|s| s.starts_with("</")) {
                i += 2;
                while let Some(ch) = char_at(src, i) {
                    if ch == '>' {
                        i += 1;
                        break;
                    }
                    if is_js_ident_start(ch) {
                        let start = i;
                        i += ch.len_utf8();
                        while let Some(part) = char_at(src, i) {
                            if is_js_ident_part(part) {
                                i += part.len_utf8();
                            } else {
                                break;
                            }
                        }
                        out.push((start..i, false));
                    } else {
                        i += ch.len_utf8();
                    }
                }
                jsx_stack.pop();
                regex_allowed = false;
                prev_word = None;
                continue;
            }
            if src.get(i..).is_some_and(|s| s.starts_with("<>")) {
                jsx_stack.push(JsxCtx::Children);
                i += 2;
                continue;
            }
            if c == '<' && char_at(src, i + 1).is_some_and(is_js_ident_start) {
                jsx_stack.push(JsxCtx::OpenTag);
                i += 1;
                regex_allowed = false;
                prev_word = None;
                continue;
            }
            if c == '{' {
                jsx_stack.push(JsxCtx::Expr { brace_depth: 0 });
                i += 1;
                regex_allowed = true;
                prev_word = None;
                continue;
            }
            if c.is_alphanumeric() || c == '_' || c == '$' {
                let start = i;
                i += c.len_utf8();
                while let Some(ch) = char_at(src, i) {
                    if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                        i += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                out.push((start..i, false));
            } else {
                i += c.len_utf8();
            }
            continue;
        }

        // Inside an opening JSX tag (`<Tag attr="val">` or `<Tag />`).
        if is_jsx && jsx_stack.last() == Some(&JsxCtx::OpenTag) {
            if src.get(i..).is_some_and(|s| s.starts_with("/>")) {
                jsx_stack.pop();
                i += 2;
                regex_allowed = false;
                prev_word = None;
                continue;
            }
            if c == '>' {
                if let Some(top) = jsx_stack.last_mut() {
                    *top = JsxCtx::Children;
                }
                i += 1;
                regex_allowed = true;
                prev_word = None;
                continue;
            }
            if c == '{' {
                jsx_stack.push(JsxCtx::Expr { brace_depth: 0 });
                i += 1;
                regex_allowed = true;
                prev_word = None;
                continue;
            }
        }

        // Resuming a template literal after a closing `}` of `${ ... }`.
        if c == '}' && template_braces.last() == Some(&0) {
            template_braces.pop();
            i += 1;
            i = scan_template_body(src, i, &mut template_braces, out);
            regex_allowed = false;
            prev_word = None;
            continue;
        }

        // Entering a JSX tag or fragment from JS expression context.
        if is_jsx
            && c == '<'
            && regex_allowed
            && matches!(jsx_stack.last(), None | Some(JsxCtx::Expr { .. }))
        {
            if src.get(i..).is_some_and(|s| s.starts_with("<>")) {
                jsx_stack.push(JsxCtx::Children);
                i += 2;
                regex_allowed = true;
                prev_word = None;
                continue;
            }
            if looks_like_jsx_open_tag(src, i) {
                jsx_stack.push(JsxCtx::OpenTag);
                i += 1;
                regex_allowed = false;
                prev_word = None;
                continue;
            }
        }

        // String literal.
        if c == '"' || c == '\'' {
            if let Some(end) = scan_string_literal(src, i) {
                out.push((i..end, false));
                i = end;
                regex_allowed = false;
                prev_word = None;
                continue;
            }
            i += 1;
            continue;
        }

        // Template literal.
        if c == '`' {
            i = scan_template_body(src, i + 1, &mut template_braces, out);
            regex_allowed = false;
            prev_word = None;
            continue;
        }

        // Regex literal (only when grammar expects an expression and not in a JSX tag).
        if c == '/' && regex_allowed && jsx_stack.last() != Some(&JsxCtx::OpenTag) {
            if let Some(end) = scan_regex_literal(src, i) {
                out.push((i..end, false));
                i = end;
                regex_allowed = false;
                prev_word = None;
                continue;
            }
        }

        // Numeric literal.
        if c.is_ascii_digit()
            || (c == '.' && char_at(src, i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let end = scan_number_literal(src, i);
            out.push((i..end, false));
            i = end;
            regex_allowed = false;
            prev_word = None;
            continue;
        }

        // Private identifier (`#field`) or regular identifier/keyword.
        if (c == '#' && char_at(src, i + 1).is_some_and(is_js_ident_start)) || is_js_ident_start(c)
        {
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
            out.push((start..i, false));
            regex_allowed = keyword_allows_regex(word);
            prev_word = Some(word);
            continue;
        }

        // Track punctuation context for regex disambiguation and nested template/JSX braces.
        if src
            .get(i..)
            .is_some_and(|s| s.starts_with("++") || s.starts_with("--"))
        {
            i += 2;
            regex_allowed = false;
            prev_word = None;
            continue;
        }
        match c {
            '(' => {
                let is_control = matches!(
                    prev_word,
                    Some("if" | "while" | "for" | "with" | "switch" | "catch")
                );
                paren_stack.push(is_control);
                regex_allowed = true;
            }
            ')' => {
                regex_allowed = paren_stack.pop().unwrap_or(false);
            }
            '{' => {
                if let Some(depth) = template_braces.last_mut() {
                    *depth += 1;
                }
                if let Some(JsxCtx::Expr { brace_depth }) = jsx_stack.last_mut() {
                    *brace_depth += 1;
                }
                regex_allowed = true;
            }
            '}' => {
                if let Some(depth) = template_braces.last_mut() {
                    *depth = depth.saturating_sub(1);
                }
                if let Some(JsxCtx::Expr { brace_depth }) = jsx_stack.last_mut() {
                    if *brace_depth == 0 {
                        jsx_stack.pop();
                        regex_allowed = false;
                        prev_word = None;
                        i += 1;
                        continue;
                    }
                    *brace_depth -= 1;
                }
                regex_allowed = true;
            }
            ']' => regex_allowed = false,
            _ => regex_allowed = true,
        }
        prev_word = None;
        i += c.len_utf8();
    }
    Ok(())
}

/// Scans template text starting right after `` ` `` or a closing `}` of `${...}`,
/// emitting the raw template element span and pushing a `0` brace depth if `${` is hit.
fn scan_template_body(
    src: &str,
    start: usize,
    template_braces: &mut Vec<usize>,
    out: &mut Vec<(Range<usize>, bool)>,
) -> usize {
    let mut i = start;
    while let Some(c) = char_at(src, i) {
        match c {
            '\\' => {
                i += 1;
                if let Some(esc) = char_at(src, i) {
                    i += esc.len_utf8();
                }
            }
            '`' => {
                if i > start {
                    out.push((start..i, false));
                }
                return i + 1;
            }
            '$' if src.get(i + 1..).is_some_and(|s| s.starts_with('{')) => {
                if i > start {
                    out.push((start..i, false));
                }
                template_braces.push(0);
                return i + 2;
            }
            _ => i += c.len_utf8(),
        }
    }
    if i > start {
        out.push((start..i, false));
    }
    i
}

fn push_delim(stack: &mut Vec<char>, open: char) {
    stack.push(open);
}

fn pop_delim(stack: &mut Vec<char>, close: char, lang: &str) -> ToolResult<()> {
    let expected = match close {
        ')' => '(',
        ']' => '[',
        '}' => '{',
        _ => return Ok(()),
    };
    match stack.pop() {
        Some(open) if open == expected => Ok(()),
        Some(open) => Err(invalid(format!(
            "Mismatched {lang} delimiter: expected closing for `{open}`, found `{close}`"
        ))),
        None => Err(invalid(format!(
            "Unmatched closing {lang} delimiter `{close}`"
        ))),
    }
}

fn ensure_balanced(stack: &[char], lang: &str) -> ToolResult<()> {
    if let Some(&open) = stack.last() {
        return Err(invalid(format!("Unclosed {lang} delimiter `{open}`")));
    }
    Ok(())
}

fn python_string_prefix_len(src: &str, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    let b0 = *bytes.get(start)?;
    let is_prefix1 = matches!(b0, b'r' | b'R' | b'u' | b'U' | b'b' | b'B' | b'f' | b'F');
    if !is_prefix1 {
        return None;
    }
    if let Some(&b1) = bytes.get(start + 1) {
        if matches!(b1, b'\'' | b'"') {
            return Some(1);
        }
        let pair = [b0.to_ascii_lowercase(), b1.to_ascii_lowercase()];
        let is_prefix2 = matches!(&pair, b"rf" | b"fr" | b"rb" | b"br");
        if is_prefix2 && matches!(bytes.get(start + 2), Some(b'\'' | b'"')) {
            return Some(2);
        }
    }
    None
}

fn scan_python_string(src: &str, start: usize, quote_pos: usize) -> ToolResult<usize> {
    let quote = char_at(src, quote_pos).ok_or_else(|| invalid("Unterminated Python string"))?;
    let triple = src.get(quote_pos..).is_some_and(|s| {
        (quote == '"' && s.starts_with("\"\"\"")) || (quote == '\'' && s.starts_with("'''"))
    });
    let mut i = quote_pos + if triple { 3 } else { 1 };
    while let Some(c) = char_at(src, i) {
        if c == '\\' {
            i += 1;
            if let Some(esc) = char_at(src, i) {
                i += esc.len_utf8();
            } else {
                return Err(invalid("Unterminated Python string escape"));
            }
            continue;
        }
        if triple {
            if (quote == '"' && src.get(i..).is_some_and(|s| s.starts_with("\"\"\"")))
                || (quote == '\'' && src.get(i..).is_some_and(|s| s.starts_with("'''")))
            {
                return Ok(i + 3);
            }
            i += c.len_utf8();
        } else {
            if matches!(c, '\n' | '\r') {
                return Err(invalid(format!(
                    "Unterminated Python string literal starting at byte {start}"
                )));
            }
            i += c.len_utf8();
            if c == quote {
                return Ok(i);
            }
        }
    }
    Err(invalid(format!(
        "Unterminated Python string literal starting at byte {start}"
    )))
}

const PY_MULTI_OPS: &[&str] = &[
    "**=", "//=", "<<=", ">>=", "...", "**", "//", "==", "!=", "<=", ">=", "<<", ">>", ":=", "->",
    "+=", "-=", "*=", "/=", "%=", "@=", "&=", "|=", "^=",
];

fn collect_python_tokens(
    src: &str,
    cancel: &CancellationToken,
    out: &mut Vec<(Range<usize>, bool)>,
) -> ToolResult<()> {
    let mut i = 0usize;
    let mut delims: Vec<char> = Vec::new();
    let mut steps = 0usize;
    while i < src.len() {
        steps += 1;
        if steps.is_multiple_of(4096) {
            cancel.check()?;
        }
        let Some(c) = char_at(src, i) else {
            break;
        };
        if c.is_whitespace() || c == '\u{FEFF}' {
            i += c.len_utf8();
            continue;
        }
        if c == '#' {
            let start = i;
            while let Some(ch) = char_at(src, i) {
                if matches!(ch, '\n' | '\r') {
                    break;
                }
                i += ch.len_utf8();
            }
            out.push((start..i, true));
            continue;
        }
        if let Some(plen) = python_string_prefix_len(src, i) {
            let end = scan_python_string(src, i, i + plen)?;
            out.push((i..end, false));
            i = end;
            continue;
        }
        if c == '"' || c == '\'' {
            let end = scan_python_string(src, i, i)?;
            out.push((i..end, false));
            i = end;
            continue;
        }
        if c.is_ascii_digit()
            || (c == '.' && char_at(src, i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let end = scan_number_literal(src, i);
            out.push((i..end, false));
            i = end;
            continue;
        }
        if c == '_' || c.is_alphabetic() {
            let start = i;
            i += c.len_utf8();
            while let Some(ch) = char_at(src, i) {
                if ch == '_' || ch.is_alphanumeric() {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            out.push((start..i, false));
            continue;
        }
        if let Some(op) = PY_MULTI_OPS
            .iter()
            .find(|op| src.get(i..).is_some_and(|s| s.starts_with(**op)))
        {
            out.push((i..i + op.len(), false));
            i += op.len();
            continue;
        }
        match c {
            '(' | '[' | '{' => push_delim(&mut delims, c),
            ')' | ']' | '}' => pop_delim(&mut delims, c, "Python")?,
            _ => {}
        }
        let end = i + c.len_utf8();
        out.push((i..end, false));
        i = end;
    }
    ensure_balanced(&delims, "Python")
}

const GO_MULTI_OPS: &[&str] = &[
    "&^=", "<<=", ">>=", "...", ":=", "<-", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>", "&^",
    "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
];

fn collect_go_tokens(
    src: &str,
    cancel: &CancellationToken,
    out: &mut Vec<(Range<usize>, bool)>,
) -> ToolResult<()> {
    let mut i = 0usize;
    let mut delims: Vec<char> = Vec::new();
    let mut steps = 0usize;
    while i < src.len() {
        steps += 1;
        if steps.is_multiple_of(4096) {
            cancel.check()?;
        }
        let Some(c) = char_at(src, i) else {
            break;
        };
        if c.is_whitespace() || c == '\u{FEFF}' {
            i += c.len_utf8();
            continue;
        }
        if src.get(i..).is_some_and(|s| s.starts_with("//")) {
            let start = i;
            i += 2;
            while let Some(ch) = char_at(src, i) {
                if matches!(ch, '\n' | '\r') {
                    break;
                }
                i += ch.len_utf8();
            }
            out.push((start..i, true));
            continue;
        }
        if src.get(i..).is_some_and(|s| s.starts_with("/*")) {
            let start = i;
            i += 2;
            let end_rel = src[i..]
                .find("*/")
                .ok_or_else(|| invalid("Unterminated Go block comment"))?;
            i += end_rel + 2;
            out.push((start..i, true));
            continue;
        }
        if c == '`' {
            let start = i;
            i += 1;
            let end_rel = src[i..]
                .find('`')
                .ok_or_else(|| invalid("Unterminated Go raw string literal"))?;
            i += end_rel + 1;
            out.push((start..i, false));
            continue;
        }
        if c == '"' || c == '\'' {
            let end = scan_string_literal(src, i).ok_or_else(|| {
                invalid(if c == '"' {
                    "Unterminated Go string literal"
                } else {
                    "Unterminated Go rune literal"
                })
            })?;
            out.push((i..end, false));
            i = end;
            continue;
        }
        if c.is_ascii_digit()
            || (c == '.' && char_at(src, i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let end = scan_number_literal(src, i);
            out.push((i..end, false));
            i = end;
            continue;
        }
        if c == '_' || c.is_alphabetic() {
            let start = i;
            i += c.len_utf8();
            while let Some(ch) = char_at(src, i) {
                if ch == '_' || ch.is_alphanumeric() {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            out.push((start..i, false));
            continue;
        }
        if let Some(op) = GO_MULTI_OPS
            .iter()
            .find(|op| src.get(i..).is_some_and(|s| s.starts_with(**op)))
        {
            out.push((i..i + op.len(), false));
            i += op.len();
            continue;
        }
        match c {
            '(' | '[' | '{' => push_delim(&mut delims, c),
            ')' | ']' | '}' => pop_delim(&mut delims, c, "Go")?,
            _ => {}
        }
        let end = i + c.len_utf8();
        out.push((i..end, false));
        i = end;
    }
    ensure_balanced(&delims, "Go")
}
