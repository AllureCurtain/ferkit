//! Central tool registry supporting category grouping, alias lookup, and Cmd+K search.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::error::{ToolError, ToolResult};
use crate::tool::{Tool, ToolCategory, ToolDescriptor};
use crate::tools;

/// Thread-safe registry of atomic tools shared by `ferkit-cli` and `ferkit-gpui`.
#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: Vec<Arc<dyn Tool>>,
    by_id_or_alias: BTreeMap<String, usize>,
}

impl ToolRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a registry pre-populated with all built-in tools.
    pub fn with_builtin_tools() -> Self {
        let mut registry = Self::new();
        tools::register_builtin_tools(&mut registry);
        registry
    }

    /// Registers a tool and rejects duplicate canonical IDs or colliding aliases.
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
    pub fn get(&self, id_or_alias: &str) -> Option<Arc<dyn Tool>> {
        let key = id_or_alias.trim().to_ascii_lowercase();
        self.by_id_or_alias
            .get(&key)
            .and_then(|&idx| self.tools.get(idx))
            .cloned()
    }

    /// Returns all registered tools in registration order.
    pub fn list(&self) -> &[Arc<dyn Tool>] {
        &self.tools
    }

    /// Groups tools by `ToolCategory` for GPUI sidebar navigation.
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

    /// Ranked search across ID, name, aliases, keywords, and summary for `Cmd+K` palette.
    pub fn search(&self, query: &str) -> Vec<Arc<dyn Tool>> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.tools.clone();
        }

        let mut scored: Vec<(i32, usize)> = self
            .tools
            .iter()
            .enumerate()
            .filter_map(|(idx, tool)| {
                let mut score = 0;
                let id = tool.id().to_ascii_lowercase();
                let name = tool.name().to_ascii_lowercase();
                if id == q || tool.aliases().iter().any(|a| a.eq_ignore_ascii_case(&q)) {
                    score += 100;
                } else if id.starts_with(&q) || name.starts_with(&q) {
                    score += 75;
                } else if id.contains(&q) || name.contains(&q) {
                    score += 50;
                }
                if tool
                    .keywords()
                    .iter()
                    .any(|kw| kw.to_ascii_lowercase().contains(&q))
                {
                    score += 35;
                }
                if tool.summary().to_ascii_lowercase().contains(&q) {
                    score += 15;
                }
                (score > 0).then_some((score, idx))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
            .into_iter()
            .map(|(_, idx)| Arc::clone(&self.tools[idx]))
            .collect()
    }

    /// Exports JSON Schema descriptors for all registered tools.
    pub fn describe_all(&self) -> Vec<ToolDescriptor> {
        self.tools.iter().map(|t| t.descriptor()).collect()
    }
}
