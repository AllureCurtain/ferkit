//! Text transformation & analysis utilities:
//! - Identifier Case Converter (`case-convert`)
//! - URL Slug Generator (`slugify`)
//! - Line Dedupe, Sort, Reverse & Clean (`line-tools`)
//! - Text Inspector & Shannon Entropy (`text-stats`)

use std::collections::BTreeSet;

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts identifiers across naming conventions (`snake_case`, `camelCase`, `PascalCase`,
/// `kebab-case`, `SCREAMING_SNAKE_CASE`, `Title Case`).
pub struct CaseConvertTool;

impl Tool for CaseConvertTool {
    fn id(&self) -> &'static str {
        "case-convert"
    }

    fn name(&self) -> &'static str {
        "Identifier Case Converter"
    }

    fn summary(&self) -> &'static str {
        "Convert identifiers across snake_case, camelCase, PascalCase, kebab-case, and SCREAMING_SNAKE_CASE"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["case"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "case", "camel", "pascal", "snake", "kebab", "constant", "naming",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "to",
            "Target Case",
            "`all` outputs every naming convention at once",
            vec![
                "all",
                "snake_case",
                "camelCase",
                "PascalCase",
                "kebab-case",
                "SCREAMING_SNAKE_CASE",
                "Title Case",
            ],
            "all",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("ferKitWorkspaceView"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let target = options.get_str("to", "all");

        if target == "all" {
            let words = split_identifier_words(raw.trim());
            let structured = json!({
                "snake_case": to_delimited(&words, "_", false),
                "SCREAMING_SNAKE_CASE": to_delimited(&words, "_", true),
                "kebab-case": to_delimited(&words, "-", false),
                "camelCase": to_camel(&words, false),
                "PascalCase": to_camel(&words, true),
                "Title Case": to_title(&words),
            });
            let pretty = serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(pretty, structured));
        }

        let converted_lines: Vec<String> = raw
            .lines()
            .map(|line| {
                let words = split_identifier_words(line);
                match target {
                    "snake_case" => to_delimited(&words, "_", false),
                    "SCREAMING_SNAKE_CASE" | "SCREAMING_SNAKE" => to_delimited(&words, "_", true),
                    "kebab-case" => to_delimited(&words, "-", false),
                    "camelCase" => to_camel(&words, false),
                    "PascalCase" => to_camel(&words, true),
                    "Title Case" => to_title(&words),
                    _ => line.to_owned(),
                }
            })
            .collect();

        Ok(ToolOutput::text(converted_lines.join("\n")))
    }
}

fn split_identifier_words(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();

    for i in 0..chars.len() {
        let c = chars[i];
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let boundary = !cur.is_empty()
            && c.is_uppercase()
            && i > 0
            && (chars[i - 1].is_lowercase()
                || chars[i - 1].is_numeric()
                || (i + 1 < chars.len()
                    && chars[i + 1].is_lowercase()
                    && chars[i - 1].is_uppercase()));
        if boundary {
            words.push(std::mem::take(&mut cur));
        }
        for lc in c.to_lowercase() {
            cur.push(lc);
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn to_delimited(words: &[String], sep: &str, upper: bool) -> String {
    let joined = words.join(sep);
    if upper {
        joined.to_uppercase()
    } else {
        joined
    }
}

fn capitalize_word(w: &str) -> String {
    let mut ch = w.chars();
    match ch.next() {
        Some(first) => {
            let mut out = String::with_capacity(w.len());
            for uc in first.to_uppercase() {
                out.push(uc);
            }
            out.push_str(ch.as_str());
            out
        }
        None => String::new(),
    }
}

fn to_camel(words: &[String], pascal: bool) -> String {
    let mut out = String::new();
    for (idx, w) in words.iter().enumerate() {
        if idx == 0 && !pascal {
            out.push_str(w);
        } else {
            out.push_str(&capitalize_word(w));
        }
    }
    out
}

fn to_title(words: &[String]) -> String {
    words
        .iter()
        .map(|w| capitalize_word(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Converts arbitrary titles into clean URL-safe slugs.
pub struct SlugifyTool;

impl Tool for SlugifyTool {
    fn id(&self) -> &'static str {
        "slugify"
    }

    fn name(&self) -> &'static str {
        "URL Slug Generator"
    }

    fn summary(&self) -> &'static str {
        "Normalize titles and strings into clean URL-friendly slugs"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["slug", "slugify", "url", "permalink", "kebab"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "separator",
            "Separator",
            "Word separator character",
            vec!["-", "_"],
            "-",
        )]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "FerKit: Blazing-Fast Rust + GPUI Developer Toolbox!",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let sep = options.get_str("separator", "-");
        let raw = input.try_borrow_text()?;
        let mut slug = String::with_capacity(raw.len());
        let mut prev_sep = true;

        for (idx, ch) in raw.chars().enumerate() {
            if idx.is_multiple_of(16_384) {
                cancel.check()?;
            }
            let mapped = fold_latin_accent(ch);
            if mapped.is_ascii_alphanumeric() {
                slug.push(mapped.to_ascii_lowercase());
                prev_sep = false;
            } else if ch.is_alphanumeric() {
                for lc in ch.to_lowercase() {
                    slug.push(lc);
                }
                prev_sep = false;
            } else if !prev_sep {
                slug.push_str(sep);
                prev_sep = true;
            }
        }
        while slug.ends_with(sep) {
            let new_len = slug.len() - sep.len();
            slug.truncate(new_len);
        }
        Ok(ToolOutput::text(slug))
    }
}

fn fold_latin_accent(ch: char) -> char {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => 'a',
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
        'ñ' | 'Ñ' => 'n',
        'ç' | 'Ç' => 'c',
        'ý' | 'ÿ' | 'Ý' => 'y',
        other => other,
    }
}

/// High-speed line operations for log processing: sort, deduplicate, reverse, trim, strip empty, number lines.
pub struct LineToolsTool;

impl Tool for LineToolsTool {
    fn id(&self) -> &'static str {
        "line-tools"
    }

    fn name(&self) -> &'static str {
        "Line Dedupe, Sort & Clean"
    }

    fn summary(&self) -> &'static str {
        "Sort, deduplicate, trim, strip blank lines, reverse, or number large multi-line lists"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["lines", "dedupe", "uniq"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "lines", "sort", "unique", "dedupe", "uniq", "trim", "reverse", "number",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::bool_opt(
                "trim",
                "Trim Lines",
                "Strip leading/trailing whitespace on each line",
                false,
            ),
            OptionSpec::bool_opt("remove_empty", "Remove Empty", "Drop blank lines", true),
            OptionSpec::bool_opt(
                "unique",
                "Deduplicate",
                "Keep only unique lines (preserving order unless sorted)",
                true,
            ),
            OptionSpec::select_opt(
                "sort",
                "Sort Order",
                "Line ordering mode",
                vec!["none", "asc", "desc", "numeric", "length"],
                "asc",
            ),
            OptionSpec::bool_opt(
                "reverse",
                "Reverse",
                "Reverse the resulting line order",
                false,
            ),
            OptionSpec::bool_opt(
                "number_lines",
                "Number Lines",
                "Prefix each output line with `1. `",
                false,
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "banana\napple\nbanana\n\ncherry\napple\n",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trim = options.get_bool("trim", false);
        let remove_empty = options.get_bool("remove_empty", true);
        let unique = options.get_bool("unique", true);
        let sort_mode = options.get_str("sort", "asc");
        let reverse = options.get_bool("reverse", false);
        let number_lines = options.get_bool("number_lines", false);

        let mut lines: Vec<String> = Vec::new();
        let mut seen = BTreeSet::new();

        for (idx, line) in raw.lines().enumerate() {
            if idx.is_multiple_of(4096) {
                cancel.check()?;
            }
            let item = if trim { line.trim() } else { line };
            if remove_empty && item.trim().is_empty() {
                continue;
            }
            if unique && !seen.insert(item.to_owned()) {
                continue;
            }
            lines.push(item.to_owned());
        }

        cancel.check()?;
        match sort_mode {
            "asc" => lines.sort(),
            "desc" => lines.sort_by(|a, b| b.cmp(a)),
            "numeric" => lines.sort_by(|a, b| {
                let na = a.trim().parse::<f64>().unwrap_or(f64::MAX);
                let nb = b.trim().parse::<f64>().unwrap_or(f64::MAX);
                na.total_cmp(&nb).then_with(|| a.cmp(b))
            }),
            "length" => lines.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b))),
            _ => {}
        }

        if reverse {
            lines.reverse();
        }

        if number_lines {
            lines = lines
                .into_iter()
                .enumerate()
                .map(|(i, l)| format!("{:>4}. {l}", i + 1))
                .collect();
        }

        Ok(ToolOutput::text(lines.join("\n")))
    }
}

/// Computes character, byte, word, line counts, and Shannon entropy in a single pass.
pub struct TextStatsTool;

impl Tool for TextStatsTool {
    fn id(&self) -> &'static str {
        "text-stats"
    }

    fn name(&self) -> &'static str {
        "Text Inspector & Entropy"
    }

    fn summary(&self) -> &'static str {
        "Analyze UTF-8 bytes, UTF-16 code units, chars, words, lines, and Shannon bits/byte entropy"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["wc", "entropy"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["stats", "count", "words", "bytes", "chars", "entropy", "wc"]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "FerKit runs 100% offline with GPU-accelerated Rope buffers.",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let bytes = raw.as_bytes();
        let byte_len = bytes.len();

        let mut char_count = 0usize;
        let mut utf16_units = 0usize;
        let mut word_count = 0usize;
        let mut in_word = false;

        for (idx, ch) in raw.chars().enumerate() {
            if idx.is_multiple_of(32_768) {
                cancel.check()?;
            }
            char_count += 1;
            utf16_units += ch.len_utf16();
            if ch.is_whitespace() {
                in_word = false;
            } else if !in_word {
                word_count += 1;
                in_word = true;
            }
        }

        let line_count = if raw.is_empty() {
            0
        } else {
            raw.lines().count()
        };

        let mut freq = [0usize; 256];
        for (idx, &b) in bytes.iter().enumerate() {
            if idx.is_multiple_of(65_536) {
                cancel.check()?;
            }
            freq[b as usize] += 1;
        }
        let mut entropy = 0.0f64;
        if byte_len > 0 {
            let total = byte_len as f64;
            for &count in &freq {
                if count > 0 {
                    let p = count as f64 / total;
                    entropy -= p * p.log2();
                }
            }
        }

        let reading_seconds = ((word_count as f64 / 220.0) * 60.0).ceil() as u64;
        let structured = json!({
            "bytes_utf8": byte_len,
            "utf16_code_units": utf16_units,
            "characters": char_count,
            "words": word_count,
            "lines": line_count,
            "shannon_entropy_bits_per_byte": (entropy * 1000.0).round() / 1000.0,
            "estimated_reading_seconds": reading_seconds,
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}
