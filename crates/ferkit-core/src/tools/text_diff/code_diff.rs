use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use imara_diff::{Algorithm, Diff, InternedInput};
use oxc_span::SourceType;
use proc_macro2::{TokenStream, TokenTree};
use serde_json::{json, Value};
use std::fmt::Write;
use std::ops::Range;

pub struct CodeDiffTool;

impl Tool for CodeDiffTool {
    fn id(&self) -> &'static str {
        "code-diff"
    }
    fn name(&self) -> &'static str {
        "Structural Code Diff"
    }
    fn summary(&self) -> &'static str {
        "Compare syntax and locate changes in Rust, JavaScript, TypeScript, TSX and JSON"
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
        ]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "language",
                "Language",
                "Language to parse",
                vec!["rust", "javascript", "typescript", "tsx", "json"],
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
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("fn f(){g(1);}", "fn f() { g(2); }"))
    }
    fn syntax_languages(&self, o: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        let language = match o.get_str("language", "rust") {
            "typescript" | "tsx" => "typescript",
            "javascript" => "javascript",
            "json" => "json",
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
    } else {
        let wrapped;
        let (text, mode, offset) = match language {
            "json" => {
                serde_json::from_str::<Value>(source).map_err(invalid)?;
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
        let tree: Value =
            serde_json::from_str(&parsed.program.to_estree_ts_json(false)).map_err(invalid)?;
        js_leaves(&tree, offset, &mut spans);
        for comment in &parsed.program.comments {
            spans.push((comment.span.start as usize..comment.span.end as usize, true));
        }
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
fn js_leaves(v: &Value, offset: usize, out: &mut Vec<(Range<usize>, bool)>) {
    match v {
        Value::Array(items) => {
            for value in items {
                js_leaves(value, offset, out);
            }
        }
        Value::Object(map) => {
            let kind = v["type"].as_str().unwrap_or("");
            if matches!(
                kind,
                "Identifier"
                    | "Literal"
                    | "PrivateIdentifier"
                    | "JSXIdentifier"
                    | "JSXText"
                    | "TemplateElement"
                    | "StringLiteral"
                    | "NumericLiteral"
            ) {
                if let (Some(a), Some(b)) = (v["start"].as_u64(), v["end"].as_u64()) {
                    out.push((
                        (a as usize).saturating_sub(offset)..(b as usize).saturating_sub(offset),
                        false,
                    ));
                }
            } else {
                for child in map.values() {
                    js_leaves(child, offset, out);
                }
            }
        }
        _ => {}
    }
}
