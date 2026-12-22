//! Multi-metric Text Distance & Similarity Analyzer (`text-similarity`, two-pane) powered by `strsim`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Computes Levenshtein, Damerau-Levenshtein, OSA, Hamming, Jaro, Jaro-Winkler, Sorensen-Dice,
/// Jaccard token similarity, Cosine character-bigram similarity, and LCS similarity via `strsim`.
pub struct TextSimilarityTool;

impl Tool for TextSimilarityTool {
    fn id(&self) -> &'static str {
        "text-similarity"
    }

    fn name(&self) -> &'static str {
        "Text Distance & Similarity"
    }

    fn summary(&self) -> &'static str {
        "Compute Levenshtein, Damerau-Levenshtein, Jaro-Winkler, Jaccard, Cosine n-gram & LCS similarity"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("Text A (Left)", "Text B (Right)", "Similarity Metrics")
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["levenshtein", "edit-distance", "similarity"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "levenshtein",
            "damerau",
            "hamming",
            "jaro",
            "winkler",
            "jaccard",
            "cosine",
            "lcs",
            "similarity",
            "distance",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::bool_opt(
            "ignore_case",
            "Ignore Case",
            "Fold strings to lowercase before computing distances",
            false,
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair(
            "FerKit is a blazing-fast offline Rust and GPUI developer toolbox.",
            "FerKit is a fast, native offline Rust + GPUI developer toolkit.",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (left_raw, right_raw) = input.try_borrow_pair()?.ok_or_else(|| {
            ToolError::InvalidInput(
                "provide two strings (left and right panes, or separated by `\\n===\\n`)".into(),
            )
        })?;
        let ignore_case = options.get_bool("ignore_case", false);
        let a_str = if ignore_case {
            left_raw.to_lowercase()
        } else {
            left_raw.into_owned()
        };
        let b_str = if ignore_case {
            right_raw.to_lowercase()
        } else {
            right_raw.into_owned()
        };

        let a: Vec<char> = a_str.chars().collect();
        let b: Vec<char> = b_str.chars().collect();
        if a.len() > 8000 || b.len() > 8000 {
            return Err(ToolError::InvalidInput(
                "text-similarity caps quadratic DP inputs at 8,000 characters per side".into(),
            ));
        }

        cancel.check()?;
        let lev = strsim::levenshtein(&a_str, &b_str);
        let lev_sim = strsim::normalized_levenshtein(&a_str, &b_str);
        let damerau = strsim::damerau_levenshtein(&a_str, &b_str);
        let hamming = strsim::hamming(&a_str, &b_str).ok();
        let jw = strsim::jaro_winkler(&a_str, &b_str);
        let sorensen_dice = strsim::sorensen_dice(&a_str, &b_str);
        let jaccard = jaccard_tokens(&a_str, &b_str);
        let cosine = cosine_bigrams(&a, &b);
        let lcs_len = lcs_length(&a, &b, cancel)?;
        let lcs_ratio = if a.len() + b.len() == 0 {
            1.0
        } else {
            (2.0 * lcs_len as f64) / (a.len() + b.len()) as f64
        };

        let structured = json!({
            "left_chars": a.len(),
            "right_chars": b.len(),
            "exact_match": a == b,
            "levenshtein_distance": lev,
            "levenshtein_similarity": round4(lev_sim),
            "damerau_levenshtein_distance": damerau,
            "hamming_distance": hamming,
            "jaro_winkler_similarity": round4(jw),
            "sorensen_dice_similarity": round4(sorensen_dice),
            "jaccard_word_similarity": round4(jaccard),
            "cosine_bigram_similarity": round4(cosine),
            "lcs_length": lcs_len,
            "lcs_dice_ratio": round4(lcs_ratio),
        });

        let hamming_display = hamming
            .map(|h| h.to_string())
            .unwrap_or_else(|| "N/A (different lengths)".to_owned());
        let report = format!(
            "Left Length:                 {} chars\n\
             Right Length:                {} chars\n\
             Exact Match:                 {}\n\
             --------------------------------------------------\n\
             Levenshtein Distance:        {}  ({:.2}% similar)\n\
             Damerau-Levenshtein Dist.:   {}\n\
             Hamming Distance:            {}\n\
             Jaro-Winkler Similarity:     {:.2}%\n\
             Sørensen-Dice Similarity:    {:.2}%\n\
             Jaccard Token Similarity:    {:.2}%\n\
             Cosine Bigram Similarity:    {:.2}%\n\
             LCS Length / Dice Ratio:     {} chars ({:.2}%)",
            a.len(),
            b.len(),
            a == b,
            lev,
            lev_sim * 100.0,
            damerau,
            hamming_display,
            jw * 100.0,
            sorensen_dice * 100.0,
            jaccard * 100.0,
            cosine * 100.0,
            lcs_len,
            lcs_ratio * 100.0,
        );
        Ok(ToolOutput::with_structured(report, structured))
    }
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn jaccard_tokens(a: &str, b: &str) -> f64 {
    let set_a: BTreeSet<&str> = a
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    let set_b: BTreeSet<&str> = b
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    if set_a.is_empty() && set_b.is_empty() {
        return 1.0;
    }
    let inter = set_a.intersection(&set_b).count();
    let uni = set_a.union(&set_b).count();
    inter as f64 / uni.max(1) as f64
}

fn cosine_bigrams(a: &[char], b: &[char]) -> f64 {
    if a.len() < 2 || b.len() < 2 {
        return if a == b { 1.0 } else { 0.0 };
    }
    let mut fa: BTreeMap<(char, char), f64> = BTreeMap::new();
    let mut fb: BTreeMap<(char, char), f64> = BTreeMap::new();
    for w in a.windows(2) {
        *fa.entry((w[0], w[1])).or_default() += 1.0;
    }
    for w in b.windows(2) {
        *fb.entry((w[0], w[1])).or_default() += 1.0;
    }
    let dot: f64 = fa
        .iter()
        .filter_map(|(k, va)| fb.get(k).map(|vb| va * vb))
        .sum();
    let na = fa.values().map(|v| v * v).sum::<f64>().sqrt();
    let nb = fb.values().map(|v| v * v).sum::<f64>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

fn lcs_length(a: &[char], b: &[char], cancel: &CancellationToken) -> ToolResult<usize> {
    let m = b.len();
    let mut prev = vec![0usize; m + 1];
    let mut curr = vec![0usize; m + 1];
    for (i, &ca) in a.iter().enumerate() {
        if i % 128 == 0 {
            cancel.check()?;
        }
        for (j, &cb) in b.iter().enumerate() {
            curr[j + 1] = if ca == cb {
                prev[j] + 1
            } else {
                prev[j + 1].max(curr[j])
            };
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    Ok(prev[m])
}
