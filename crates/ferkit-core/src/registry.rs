//! Central tool registry supporting category grouping, alias lookup, and fuzzy Cmd+K search.

use std::collections::BTreeMap;
use std::sync::Arc;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::error::{ToolError, ToolResult};
use crate::tool::{Tool, ToolCategory, ToolDescriptor};
use crate::tools;

/// Single ranked search hit returned by [`ToolRegistry::search_with_highlights`].
#[derive(Clone)]
pub struct SearchHit {
    /// Matched tool instance.
    pub tool: Arc<dyn Tool>,
    /// Composite relevance score (higher is better).
    pub score: u32,
    /// Sorted unique Unicode scalar (char) indices matched within `tool.name()`.
    pub name_indices: Vec<u32>,
    /// Sorted unique Unicode scalar (char) indices matched within `tool.id()`.
    pub id_indices: Vec<u32>,
}

/// Runs `nucleo-matcher` fuzzy matching of `query` against `haystack`, returning the match
/// score and sorted unique character indices in `haystack`.
#[must_use]
pub fn fuzzy_match_indices(haystack: &str, query: &str) -> Option<(u32, Vec<u32>)> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }
    let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();
    let mut indices = Vec::new();
    let score = pattern.indices(
        Utf32Str::new(haystack, &mut buf),
        &mut matcher,
        &mut indices,
    )?;
    indices.sort_unstable();
    indices.dedup();
    Some((score, indices))
}

/// Thread-safe registry of atomic tools shared by `ferkit-cli` and `ferkit-gpui`.
#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: Vec<Arc<dyn Tool>>,
    by_id_or_alias: BTreeMap<String, usize>,
}

impl ToolRegistry {
    /// Creates an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a registry pre-populated with all built-in tools.
    #[must_use]
    pub fn with_builtin_tools() -> Self {
        let mut registry = Self::new();
        tools::register_builtin_tools(&mut registry);
        registry
    }

    /// Registers a tool and rejects duplicate canonical IDs or colliding aliases.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::Execution`] if the tool's canonical ID or any alias collides with an
    /// existing registration (or with its own ID).
    pub fn try_register<T: Tool + 'static>(&mut self, tool: T) -> ToolResult<()> {
        let id_key = tool.id().to_ascii_lowercase();
        if self.by_id_or_alias.contains_key(&id_key) {
            return Err(ToolError::Execution(format!(
                "duplicate tool id or alias `{}`",
                tool.id()
            )));
        }
        let aliases: Vec<String> = tool
            .aliases()
            .iter()
            .map(|a| a.to_ascii_lowercase())
            .collect();
        for alias in &aliases {
            if alias == &id_key || self.by_id_or_alias.contains_key(alias) {
                return Err(ToolError::Execution(format!(
                    "alias `{alias}` for tool `{}` collides with an existing tool ID or alias",
                    tool.id()
                )));
            }
        }

        let idx = self.tools.len();
        self.tools.push(Arc::new(tool));
        self.by_id_or_alias.insert(id_key, idx);
        for alias in aliases {
            self.by_id_or_alias.insert(alias, idx);
        }
        Ok(())
    }

    /// Registers a tool and indexes its canonical `id()` and `aliases()`.
    ///
    /// Replaces an existing tool in-place if the exact canonical ID is already registered,
    /// avoiding ghost duplicate entries in `list()`.
    pub fn register<T: Tool + 'static>(&mut self, tool: T) {
        let id_key = tool.id().to_ascii_lowercase();
        if let Some(&existing_idx) = self.by_id_or_alias.get(&id_key) {
            if self.tools[existing_idx].id().eq_ignore_ascii_case(&id_key) {
                self.by_id_or_alias.retain(|_, v| *v != existing_idx);
                let aliases: Vec<String> = tool
                    .aliases()
                    .iter()
                    .map(|a| a.to_ascii_lowercase())
                    .collect();
                self.tools[existing_idx] = Arc::new(tool);
                self.by_id_or_alias.insert(id_key, existing_idx);
                for alias in aliases {
                    self.by_id_or_alias.entry(alias).or_insert(existing_idx);
                }
                return;
            }
        }
        let idx = self.tools.len();
        let aliases: Vec<String> = tool
            .aliases()
            .iter()
            .map(|a| a.to_ascii_lowercase())
            .collect();
        self.tools.push(Arc::new(tool));
        self.by_id_or_alias.insert(id_key, idx);
        for alias in aliases {
            self.by_id_or_alias.entry(alias).or_insert(idx);
        }
    }

    /// Looks up a tool by canonical ID or alias (case-insensitive).
    #[must_use]
    pub fn get(&self, id_or_alias: &str) -> Option<Arc<dyn Tool>> {
        let key = id_or_alias.trim().to_ascii_lowercase();
        self.by_id_or_alias
            .get(&key)
            .and_then(|&idx| self.tools.get(idx))
            .cloned()
    }

    /// Returns all registered tools in registration order.
    #[must_use]
    pub fn list(&self) -> &[Arc<dyn Tool>] {
        &self.tools
    }

    /// Groups tools by `ToolCategory` for GPUI sidebar navigation.
    #[must_use]
    pub fn by_category(&self) -> BTreeMap<ToolCategory, Vec<Arc<dyn Tool>>> {
        let mut grouped: BTreeMap<ToolCategory, Vec<Arc<dyn Tool>>> = BTreeMap::new();
        for tool in &self.tools {
            grouped
                .entry(tool.category())
                .or_default()
                .push(Arc::clone(tool));
        }
        grouped
    }

    /// Ranked fuzzy search across ID, name, aliases, keywords, and summary for `Cmd+K` palette.
    #[must_use]
    pub fn search(&self, query: &str) -> Vec<Arc<dyn Tool>> {
        self.search_with_highlights(query)
            .into_iter()
            .map(|hit| hit.tool)
            .collect()
    }

    /// Ranked fuzzy search returning both tools and matched character indices for UI highlighting.
    #[must_use]
    pub fn search_with_highlights(&self, query: &str) -> Vec<SearchHit> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self
                .tools
                .iter()
                .cloned()
                .map(|tool| SearchHit {
                    tool,
                    score: 0,
                    name_indices: Vec::new(),
                    id_indices: Vec::new(),
                })
                .collect();
        }

        let q_lower = trimmed.to_ascii_lowercase();
        let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
        let mut matcher = Matcher::new(Config::DEFAULT);
        let mut buf = Vec::new();

        let mut scored: Vec<(u32, usize, Vec<u32>, Vec<u32>)> = self
            .tools
            .iter()
            .enumerate()
            .filter_map(|(idx, tool)| {
                let id = tool.id();
                let name = tool.name();
                let id_lower = id.to_ascii_lowercase();
                let name_lower = name.to_ascii_lowercase();

                let mut best_score: u32 = 0;

                let mut id_indices = Vec::new();
                if let Some(s) =
                    pattern.indices(Utf32Str::new(id, &mut buf), &mut matcher, &mut id_indices)
                {
                    id_indices.sort_unstable();
                    id_indices.dedup();
                    best_score = best_score.max(s.saturating_mul(4).saturating_add(4_000));
                }

                let mut name_indices = Vec::new();
                if let Some(s) = pattern.indices(
                    Utf32Str::new(name, &mut buf),
                    &mut matcher,
                    &mut name_indices,
                ) {
                    name_indices.sort_unstable();
                    name_indices.dedup();
                    best_score = best_score.max(s.saturating_mul(4).saturating_add(3_000));
                }

                for alias in tool.aliases() {
                    if let Some(s) = pattern.score(Utf32Str::new(alias, &mut buf), &mut matcher) {
                        best_score = best_score.max(s.saturating_mul(3).saturating_add(2_500));
                    }
                }

                for kw in tool.keywords() {
                    if let Some(s) = pattern.score(Utf32Str::new(kw, &mut buf), &mut matcher) {
                        best_score = best_score.max(s.saturating_mul(2).saturating_add(1_500));
                    }
                }

                if let Some(s) =
                    pattern.score(Utf32Str::new(tool.summary(), &mut buf), &mut matcher)
                {
                    best_score = best_score.max(s.saturating_add(500));
                }

                // Multi-word queries (e.g. "aes encrypt", "json yaml") may span multiple fields.
                if best_score == 0 && trimmed.contains(char::is_whitespace) {
                    let mut combined =
                        String::with_capacity(id.len() + name.len() + tool.summary().len() + 64);
                    combined.push_str(id);
                    combined.push(' ');
                    combined.push_str(name);
                    for a in tool.aliases() {
                        combined.push(' ');
                        combined.push_str(a);
                    }
                    for k in tool.keywords() {
                        combined.push(' ');
                        combined.push_str(k);
                    }
                    combined.push(' ');
                    combined.push_str(tool.summary());
                    if let Some(s) = pattern.score(Utf32Str::new(&combined, &mut buf), &mut matcher)
                    {
                        best_score = s.saturating_add(200);
                    }
                }

                // Boost exact and prefix hits so canonical lookups always win cleanly.
                if id_lower == q_lower
                    || tool
                        .aliases()
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(&q_lower))
                {
                    best_score = best_score.saturating_add(100_000);
                    if id_lower == q_lower && id_indices.is_empty() {
                        id_indices = (0..id.chars().count() as u32).collect();
                    }
                } else if id_lower.starts_with(&q_lower) || name_lower.starts_with(&q_lower) {
                    best_score = best_score.saturating_add(20_000);
                } else if id_lower.contains(&q_lower) || name_lower.contains(&q_lower) {
                    best_score = best_score.saturating_add(8_000);
                }

                (best_score > 0).then_some((best_score, idx, name_indices, id_indices))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
            .into_iter()
            .map(|(score, idx, name_indices, id_indices)| SearchHit {
                tool: Arc::clone(&self.tools[idx]),
                score,
                name_indices,
                id_indices,
            })
            .collect()
    }

    /// Exports JSON Schema descriptors for all registered tools.
    #[must_use]
    pub fn describe_all(&self) -> Vec<ToolDescriptor> {
        self.tools.iter().map(|t| t.descriptor()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{fuzzy_match_indices, ToolRegistry};

    #[test]
    fn fuzzy_search_matches_abbreviations_and_returns_highlights() {
        let reg = ToolRegistry::with_builtin_tools();

        // Fuzzy non-contiguous abbreviations must match via nucleo-matcher.
        let hits = reg.search_with_highlights("jsnfmt");
        assert!(
            hits.iter().take(5).any(|h| h.tool.id() == "json-format"),
            "expected json-format in top fuzzy hits for 'jsnfmt', got: {:?}",
            hits.iter().take(5).map(|h| h.tool.id()).collect::<Vec<_>>()
        );
        let jf = hits.iter().find(|h| h.tool.id() == "json-format").unwrap();
        assert!(!jf.id_indices.is_empty());

        let b64 = reg.search_with_highlights("b64dec");
        assert!(
            b64.iter().take(5).any(|h| h.tool.id() == "base64-decode"),
            "expected base64-decode in top fuzzy hits for 'b64dec'"
        );

        // Exact ID/alias must still rank #1.
        let exact = reg.search_with_highlights("jwt-decode");
        assert_eq!(exact[0].tool.id(), "jwt-decode");

        // Unicode / CJK fuzzy indices helper works cleanly.
        let (_, cjk_idx) = fuzzy_match_indices("二维码生成与解码", "二码").unwrap();
        assert_eq!(cjk_idx, vec![0, 2]);
    }
}
