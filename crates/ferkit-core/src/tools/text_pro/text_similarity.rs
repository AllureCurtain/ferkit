//! Multi-metric Text Distance & Similarity Analyzer (`text-similarity`, two-pane).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

/// Computes Levenshtein, Damerau-Levenshtein, Hamming, Jaro-Winkler, Jaccard token similarity,
/// Cosine character-bigram similarity, and LCS similarity between two text buffers.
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

        let lev = levenshtein(&a, &b, cancel)?;
        let damerau = damerau_levenshtein(&a, &b, cancel)?;
        let max_len = a.len().max(b.len());
        let lev_sim = if max_len == 0 {
            1.0
        } else {
            1.0 - (lev as f64 / max_len as f64)
        };
        let hamming = if a.len() == b.len() {
            Some(a.iter().zip(b.iter()).filter(|(x, y)| x != y).count())
        } else {
            None
        };
        let jw = jaro_winkler(&a, &b);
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

fn levenshtein(a: &[char], b: &[char], cancel: &CancellationToken) -> ToolResult<usize> {
    let m = b.len();
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut curr = vec![0usize; m + 1];
    for (i, &ca) in a.iter().enumerate() {
        if i % 128 == 0 {
            cancel.check()?;
        }
        curr[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    Ok(prev[m])
}

fn damerau_levenshtein(a: &[char], b: &[char], cancel: &CancellationToken) -> ToolResult<usize> {
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in dp.iter_mut().enumerate().take(n + 1) {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate().take(m + 1) {
        *cell = j;
    }
    for i in 1..=n {
        if i % 128 == 0 {
            cancel.check()?;
        }
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(dp[i - 2][j - 2] + 1);
            }
            dp[i][j] = best;
        }
    }
    Ok(dp[n][m])
}

fn jaro_winkler(a: &[char], b: &[char]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let match_dist = (a.len().max(b.len()) / 2).saturating_sub(1);
    let mut a_matched = vec![false; a.len()];
    let mut b_matched = vec![false; b.len()];
    let mut matches = 0usize;

    for (i, &ca) in a.iter().enumerate() {
        let start = i.saturating_sub(match_dist);
        let end = (i + match_dist + 1).min(b.len());
        for j in start..end {
            if !b_matched[j] && ca == b[j] {
                a_matched[i] = true;
                b_matched[j] = true;
                matches += 1;
                break;
            }
        }
    }
    if matches == 0 {
        return 0.0;
    }
    let mut t = 0usize;
    let mut k = 0usize;
    for (i, &matched) in a_matched.iter().enumerate() {
        if !matched {
            continue;
        }
        while !b_matched[k] {
            k += 1;
        }
        if a[i] != b[k] {
            t += 1;
        }
        k += 1;
    }
    let m = matches as f64;
    let jaro = (m / a.len() as f64 + m / b.len() as f64 + (m - (t as f64 / 2.0)) / m) / 3.0;
    let prefix = a
        .iter()
        .zip(b.iter())
        .take(4)
        .take_while(|(x, y)| x == y)
        .count() as f64;
    jaro + prefix * 0.1 * (1.0 - jaro)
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
