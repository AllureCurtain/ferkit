//! Offline LLM Token Estimator, Context Budget & Semantic Prompt Chunker (`llm-token`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Estimates LLM token counts across English, source code, and CJK text (calibrated to modern
/// BPE tokenizers like GPT-4o / Claude / DeepSeek), shows context window & cost breakdowns,
/// or splits long prompts into overlapping token-budgeted chunks.
pub struct LlmTokenTool;

impl Tool for LlmTokenTool {
    fn id(&self) -> &'static str {
        "llm-token"
    }

    fn name(&self) -> &'static str {
        "LLM Token Estimator & Chunker"
    }

    fn summary(&self) -> &'static str {
        "Estimate LLM token counts & context budgets (Claude/GPT/DeepSeek) or split prompts into overlapping chunks"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["tokens", "token-count", "prompt-split"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "llm",
            "token",
            "tokenizer",
            "claude",
            "gpt",
            "deepseek",
            "prompt",
            "chunk",
            "rag",
            "context",
            "cost",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Estimate token counts & model context fit, or split text into token-budgeted chunks",
                vec!["estimate", "chunk"],
                "estimate",
            ),
            OptionSpec::int_opt(
                "max_tokens",
                "Chunk Token Limit",
                "Maximum estimated tokens per chunk in `chunk` mode (32–65536)",
                512,
                Some(32),
                Some(65536),
            ),
            OptionSpec::int_opt(
                "overlap",
                "Overlap Tokens",
                "Estimated token overlap carried across consecutive chunks (0–2048)",
                64,
                Some(0),
                Some(2048),
            ),
            OptionSpec::select_opt(
                "tokenizer",
                "Token Counter",
                "Counting method: `auto` uses exact tiktoken BPE when built with the `tiktoken` feature (otherwise the offline heuristic); `heuristic` forces the offline estimator",
                #[cfg(feature = "tiktoken")]
                vec!["auto", "heuristic", "o200k_base", "cl100k_base"],
                #[cfg(not(feature = "tiktoken"))]
                vec!["auto", "heuristic"],
                "auto",
            ),
            OptionSpec::text_opt(
                "custom_price_per_m",
                "Custom Input Price (USD / 1M tokens)",
                "Optional decimal price per million input tokens to add a `Custom` row in the pricing table",
                "",
            ),
            OptionSpec::int_opt(
                "custom_context_window",
                "Custom Context Window",
                "Context window (tokens) used for the `Custom` pricing row",
                128_000,
                Some(1_024),
                Some(10_000_000),
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, None)
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("FerKit provides 112 offline developer utilities across desktop GPUI, CLI pipelines, and a built-in MCP server.\n同时支持中英文与代码混合文本的 Token 估算和上下文分块。"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "estimate");
        let max_tokens = options.get_i64("max_tokens", 512).clamp(32, 65536) as usize;
        let overlap = options
            .get_i64("overlap", 64)
            .clamp(0, (max_tokens / 2) as i64) as usize;

        let counting = Counting::resolve(options)?;
        let stats = estimate_tokens(&raw);
        let total_tokens = counting.count(&raw);

        match mode {
            "estimate" => {
                let custom_price = parse_custom_price(options)?;
                let custom_ctx = options
                    .get_i64("custom_context_window", 128_000)
                    .clamp(1_024, 10_000_000) as usize;
                let mut models: Vec<(String, usize, f64)> = vec![
                    ("Claude Sonnet 4.x (200K)".to_owned(), 200_000usize, 3.00f64),
                    ("Claude Opus 4.x (200K)".to_owned(), 200_000, 15.00),
                    ("GPT-4o / o200k (128K)".to_owned(), 128_000, 2.50),
                    ("DeepSeek V3 / R1 (128K)".to_owned(), 128_000, 0.27),
                    ("Gemini 2.5 Pro (1M)".to_owned(), 1_000_000, 1.25),
                ];
                if let Some(price) = custom_price {
                    models.push((
                        format!("Custom ({}K)", custom_ctx / 1_000),
                        custom_ctx,
                        price,
                    ));
                }

                let token_detail = if counting.is_exact() {
                    format!("exact {} BPE via tiktoken", counting.label())
                } else {
                    format!(
                        "BPE heuristic; range {}–{}",
                        (total_tokens as f64 * 0.90).floor() as usize,
                        (total_tokens as f64 * 1.12).ceil() as usize
                    )
                };
                let mut model_rows = Vec::new();
                let mut lines = vec![
                    format!("Estimated Tokens:  ~{} ({})", total_tokens, token_detail),
                    format!(
                        "Characters / Bytes: {} chars / {} UTF-8 bytes ({} lines, {} words)",
                        stats.chars, stats.bytes, stats.lines, stats.words
                    ),
                    format!(
                        "Composition:        ASCII words={}, CJK chars={}, Symbols/Code={}, Whitespace={}",
                        stats.ascii_words, stats.cjk_chars, stats.symbols, stats.whitespace
                    ),
                    String::new(),
                    format!(
                        "{:<28} {:>10} {:>14}",
                        "Reference Model", "Ctx Fill", "Est. Input Cost"
                    ),
                    "-".repeat(56),
                ];

                for (name, ctx, price_per_m) in &models {
                    let ctx = *ctx;
                    let pct = (total_tokens as f64 / ctx as f64) * 100.0;
                    let cost = (total_tokens as f64 / 1_000_000.0) * *price_per_m;
                    lines.push(format!("{:<28} {:>9.3}%   ${:.6}", name, pct, cost));
                    model_rows.push(json!({
                        "model": name,
                        "context_window": ctx,
                        "estimated_input_usd": (cost * 1_000_000.0).round() / 1_000_000.0,
                        "context_fill_percent": (pct * 10000.0).round() / 10000.0,
                    }));
                }

                let structured = json!({
                    "estimated_tokens": total_tokens,
                    "tokenizer": counting.label(),
                    "exact": counting.is_exact(),
                    "heuristic_tokens": stats.tokens,
                    "chars": stats.chars,
                    "utf8_bytes": stats.bytes,
                    "words": stats.words,
                    "lines": stats.lines,
                    "cjk_chars": stats.cjk_chars,
                    "models": model_rows,
                });
                Ok(ToolOutput::with_structured(lines.join("\n"), structured))
            }
            "chunk" => {
                let chunks = chunk_by_tokens(&raw, max_tokens, overlap, cancel, counting)?;
                let mut out_lines = vec![format!(
                    "Split ~{} tokens into {} chunk(s) (max_tokens={}, overlap={}, tokenizer={}):",
                    total_tokens,
                    chunks.len(),
                    max_tokens,
                    overlap,
                    counting.label()
                )];
                let mut chunk_json = Vec::with_capacity(chunks.len());
                for (i, ch) in chunks.iter().enumerate() {
                    let est = counting.count(ch);
                    out_lines.push(format!(
                        "\n=== Chunk {}/{} (~{} tokens) ===",
                        i + 1,
                        chunks.len(),
                        est
                    ));
                    out_lines.push(ch.clone());
                    chunk_json.push(json!({
                        "index": i + 1,
                        "estimated_tokens": est,
                        "chars": ch.chars().count(),
                        "text": ch,
                    }));
                }
                let structured = json!({
                    "total_estimated_tokens": total_tokens,
                    "tokenizer": counting.label(),
                    "exact": counting.is_exact(),
                    "max_tokens": max_tokens,
                    "overlap": overlap,
                    "chunk_count": chunks.len(),
                    "chunks": chunk_json,
                });
                Ok(ToolOutput::with_structured(
                    out_lines.join("\n"),
                    structured,
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

/// Token-counting strategy selected by the `tokenizer` option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counting {
    Heuristic,
    #[cfg(feature = "tiktoken")]
    O200kBase,
    #[cfg(feature = "tiktoken")]
    Cl100kBase,
}

impl Counting {
    fn resolve(options: &ToolOptions) -> ToolResult<Self> {
        match options.get_str("tokenizer", "auto") {
            "heuristic" => Ok(Self::Heuristic),
            "auto" => {
                #[cfg(feature = "tiktoken")]
                {
                    Ok(Self::O200kBase)
                }
                #[cfg(not(feature = "tiktoken"))]
                {
                    Ok(Self::Heuristic)
                }
            }
            "o200k_base" => {
                #[cfg(feature = "tiktoken")]
                {
                    Ok(Self::O200kBase)
                }
                #[cfg(not(feature = "tiktoken"))]
                {
                    Err(ToolError::InvalidOption {
                        key: "tokenizer".to_owned(),
                        reason: "`o200k_base` requires the `tiktoken` cargo feature (`--features tiktoken`); use `auto` or `heuristic` instead".to_owned(),
                    })
                }
            }
            "cl100k_base" => {
                #[cfg(feature = "tiktoken")]
                {
                    Ok(Self::Cl100kBase)
                }
                #[cfg(not(feature = "tiktoken"))]
                {
                    Err(ToolError::InvalidOption {
                        key: "tokenizer".to_owned(),
                        reason: "`cl100k_base` requires the `tiktoken` cargo feature (`--features tiktoken`); use `auto` or `heuristic` instead".to_owned(),
                    })
                }
            }
            other => Err(ToolError::InvalidOption {
                key: "tokenizer".to_owned(),
                reason: format!(
                    "unsupported tokenizer `{other}` (expected auto, heuristic, o200k_base, or cl100k_base)"
                ),
            }),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Heuristic => "heuristic",
            #[cfg(feature = "tiktoken")]
            Self::O200kBase => "o200k_base",
            #[cfg(feature = "tiktoken")]
            Self::Cl100kBase => "cl100k_base",
        }
    }

    fn is_exact(self) -> bool {
        !matches!(self, Self::Heuristic)
    }

    fn count(self, text: &str) -> usize {
        match self {
            Self::Heuristic => estimate_tokens(text).tokens,
            #[cfg(feature = "tiktoken")]
            Self::O200kBase => tiktoken_rs::o200k_base_singleton()
                .encode_ordinary(text)
                .len(),
            #[cfg(feature = "tiktoken")]
            Self::Cl100kBase => tiktoken_rs::cl100k_base_singleton()
                .encode_ordinary(text)
                .len(),
        }
    }
}

fn parse_custom_price(options: &ToolOptions) -> ToolResult<Option<f64>> {
    let raw = options.get_str("custom_price_per_m", "").trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let price: f64 = raw.parse().map_err(|_| ToolError::InvalidOption {
        key: "custom_price_per_m".to_owned(),
        reason: format!("`{raw}` is not a valid decimal price"),
    })?;
    if !price.is_finite() || price < 0.0 {
        return Err(ToolError::InvalidOption {
            key: "custom_price_per_m".to_owned(),
            reason: "price must be a finite, non-negative number".to_owned(),
        });
    }
    Ok(Some(price))
}

struct TokenEstimate {
    tokens: usize,
    chars: usize,
    bytes: usize,
    words: usize,
    lines: usize,
    ascii_words: usize,
    cjk_chars: usize,
    symbols: usize,
    whitespace: usize,
}

/// Calibrated multi-script BPE token estimator (matches cl100k/o200k/Claude within ~5–10% offline).
fn estimate_tokens(text: &str) -> TokenEstimate {
    let mut est: f64 = 0.0;
    let mut ascii_words = 0usize;
    let mut cjk_chars = 0usize;
    let mut symbols = 0usize;
    let mut whitespace = 0usize;

    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphabetic() || chars[i] == '\'') {
                i += 1;
            }
            let len = i - start;
            ascii_words += 1;
            // Common English words <= 6 chars are usually 1 token; longer words split ~4.2 chars/token
            est += if len <= 6 {
                1.0
            } else {
                (len as f64 / 4.2).ceil()
            };
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let len = i - start;
            // Modern BPE tokenizers pack up to 3 digits per token
            est += (len as f64 / 3.0).ceil();
        } else if is_cjk_char(c) {
            cjk_chars += 1;
            // Modern BPE tokenizers average ~1.35 tokens per CJK ideograph / Hangul / Kana
            est += 1.35;
            i += 1;
        } else if c.is_whitespace() {
            let start = i;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let len = i - start;
            whitespace += len;
            // Indentation / newlines: single space merges into next word, runs cost ~1 token per 4 spaces
            if len > 1 || c == '\n' {
                est += ((len as f64) / 4.0).ceil().min(len as f64);
            }
        } else {
            symbols += 1;
            est += 0.85;
            i += 1;
        }
    }

    TokenEstimate {
        tokens: est.ceil().max(if text.is_empty() { 0.0 } else { 1.0 }) as usize,
        chars: chars.len(),
        bytes: text.len(),
        words: text.split_whitespace().count(),
        lines: text.lines().count().max(usize::from(!text.is_empty())),
        ascii_words,
        cjk_chars,
        symbols,
        whitespace,
    }
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xFF00..=0xFFEF
    )
}

fn chunk_by_tokens(
    text: &str,
    max_tokens: usize,
    overlap: usize,
    cancel: &CancellationToken,
    counting: Counting,
) -> ToolResult<Vec<String>> {
    // Split into atomic units (lines/sentences) first so chunks break cleanly on natural boundaries
    let mut units: Vec<String> = Vec::new();
    for line in text.split_inclusive('\n') {
        if counting.count(line) <= max_tokens {
            units.push(line.to_owned());
        } else {
            // Hard-split oversized single line by character slices
            let chars: Vec<char> = line.chars().collect();
            let step = (max_tokens * 3).max(32);
            for slice in chars.chunks(step) {
                units.push(slice.iter().collect());
            }
        }
    }

    let mut chunks = Vec::new();
    let mut idx = 0usize;
    while idx < units.len() {
        cancel.check()?;
        let mut buf = String::new();
        let mut tok_sum = 0usize;
        let start_idx = idx;
        while idx < units.len() {
            let u_tok = counting.count(&units[idx]);
            if tok_sum > 0 && tok_sum + u_tok > max_tokens {
                break;
            }
            buf.push_str(&units[idx]);
            tok_sum += u_tok;
            idx += 1;
        }
        chunks.push(buf.trim_end().to_owned());
        if idx >= units.len() {
            break;
        }
        if overlap > 0 {
            let mut back_toks = 0usize;
            let mut next_idx = idx;
            while next_idx > start_idx + 1 {
                let prev_tok = counting.count(&units[next_idx - 1]);
                if back_toks + prev_tok > overlap {
                    break;
                }
                back_toks += prev_tok;
                next_idx -= 1;
            }
            idx = next_idx;
        }
    }
    Ok(chunks)
}
