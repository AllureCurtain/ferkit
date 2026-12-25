//! Multi-step Recipe / Pipeline engine (`"url-decode | base64-decode | json-format"`).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::registry::ToolRegistry;
use crate::schema::ToolOptions;
use crate::tool::{ToolInput, ToolOutput};

/// A single step inside a pipeline recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineStep {
    pub tool_id: String,
    pub raw_options: Vec<(String, String)>,
}

/// Target selector for a [`RecipeOverride`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverrideTarget {
    /// Applies to the unique step in the pipeline whose schema declares `key`.
    AnyUnique,
    /// Applies to a specific 1-based step number (e.g. `1.indent=4`).
    StepIndex(usize),
    /// Applies to steps matching a tool ID or alias (e.g. `json-format.indent=4`).
    ToolId(String),
}

/// Option override applied to a [`Pipeline`] before execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeOverride {
    pub target: OverrideTarget,
    pub key: String,
    pub value: String,
}

impl RecipeOverride {
    /// Parses `key=val`, `1.key=val`, or `tool-id.key=val` into a [`RecipeOverride`].
    pub fn parse(spec: &str) -> ToolResult<Self> {
        let (lhs, value) = spec.split_once('=').ok_or_else(|| {
            ToolError::InvalidInput(format!(
                "invalid recipe override `{spec}` (expected `[target.]key=value`)"
            ))
        })?;
        let lhs = lhs.trim();
        if lhs.is_empty() {
            return Err(ToolError::InvalidInput(format!(
                "empty option key in recipe override `{spec}`"
            )));
        }

        let (target, key) = if let Some((target_raw, key_raw)) = lhs.split_once('.') {
            let target_str = target_raw.trim();
            let key = key_raw.trim();
            if target_str.is_empty() || key.is_empty() {
                return Err(ToolError::InvalidInput(format!(
                    "invalid recipe override `{spec}` (expected `<step|tool-id>.<key>=<value>`)"
                )));
            }
            let target = if target_str.chars().all(|c| c.is_ascii_digit()) {
                let step = target_str.parse::<usize>().map_err(|_| {
                    ToolError::InvalidInput(format!(
                        "invalid step index `{target_str}` in recipe override `{spec}`"
                    ))
                })?;
                if step == 0 {
                    return Err(ToolError::InvalidInput(
                        "step index in recipe override must be 1-based (>= 1)".to_owned(),
                    ));
                }
                OverrideTarget::StepIndex(step)
            } else {
                OverrideTarget::ToolId(target_str.to_owned())
            };
            (target, key)
        } else {
            (OverrideTarget::AnyUnique, lhs)
        };

        Ok(Self {
            target,
            key: key.to_owned(),
            value: value.to_owned(),
        })
    }
}

/// Execution timing and output trace for a single step.
#[derive(Debug, Clone, Serialize)]
pub struct StepTrace {
    pub step: usize,
    pub tool_id: String,
    pub duration_us: u128,
    pub output_bytes: usize,
    /// Captures the intermediate output produced by this step when requested by the GPUI
    /// Visual Pipeline Composer; empty when `capture_step_outputs` is `false`.
    #[serde(skip_serializing)]
    pub output_text: String,
}

/// Result of running a complete multi-tool pipeline.
#[derive(Debug, Clone, Serialize)]
pub struct PipelineReport {
    pub final_output: ToolOutput,
    pub steps: Vec<StepTrace>,
    pub total_duration_us: u128,
}

/// Composable CyberChef-style pipeline runner shared between CLI and GPUI.
#[derive(Debug, Clone, Default)]
pub struct Pipeline {
    steps: Vec<PipelineStep>,
}

impl Pipeline {
    /// Parses a pipe expression like:
    /// `"url-decode | base64-decode | json-query filter='.items[] | .name'"`
    ///
    /// Top-level `|` characters outside single or double quotes split steps,
    /// while quoted option values (`key="a b | c"` or `'key=a | b'`) are preserved intact.
    pub fn parse(spec: &str) -> ToolResult<Self> {
        let mut steps = Vec::new();
        for raw_segment in split_unquoted_pipes(spec)? {
            let trimmed = raw_segment.trim();
            if trimmed.is_empty() {
                continue;
            }
            let tokens = tokenize_step_args(trimmed)?;
            let mut iter = tokens.into_iter();
            let tool_id = iter
                .next()
                .ok_or_else(|| ToolError::InvalidInput("empty pipeline step".to_owned()))?;

            let mut raw_options = Vec::new();
            for token in iter {
                let (k, v) = token.split_once('=').ok_or_else(|| {
                    ToolError::InvalidInput(format!(
                        "invalid step argument `{token}` in `{trimmed}` (expected `key=value`)"
                    ))
                })?;
                raw_options.push((k.trim().to_owned(), v.to_owned()));
            }
            steps.push(PipelineStep {
                tool_id,
                raw_options,
            });
        }

        if steps.is_empty() {
            return Err(ToolError::InvalidInput(
                "pipeline must contain at least one step".to_owned(),
            ));
        }

        Ok(Self { steps })
    }

    /// Parses only the `key=value` option string of a single step (used by GPUI's per-step option input),
    /// supporting shell quotes such as `filter='.items[] | .id' sort_keys=true`.
    pub fn parse_step_options(raw_args: &str) -> ToolResult<Vec<(String, String)>> {
        let trimmed = raw_args.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let tokens = tokenize_step_args(trimmed)?;
        let mut raw_options = Vec::with_capacity(tokens.len());
        for token in tokens {
            let (k, v) = token.split_once('=').ok_or_else(|| {
                ToolError::InvalidInput(format!(
                    "invalid step argument `{token}` (expected `key=value`)"
                ))
            })?;
            let key = k.trim();
            if key.is_empty() {
                return Err(ToolError::InvalidInput(format!(
                    "empty option key in `{token}`"
                )));
            }
            raw_options.push((key.to_owned(), v.to_owned()));
        }
        Ok(raw_options)
    }

    pub fn steps(&self) -> &[PipelineStep] {
        &self.steps
    }

    /// Formats a pipeline back into a shell-safe `ferkit pipe` recipe string
    /// (e.g. `url-decode | base64-decode | json-query filter=".roles | .[1]"`).
    pub fn to_recipe_string(&self) -> String {
        self.steps
            .iter()
            .map(|step| {
                if step.raw_options.is_empty() {
                    step.tool_id.clone()
                } else {
                    format!(
                        "{} {}",
                        step.tool_id,
                        format_step_options(&step.raw_options)
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

    /// Creates a `Pipeline` directly from structured `PipelineStep` items (used by GPUI Recipe Composer).
    pub fn from_steps(steps: Vec<PipelineStep>) -> Self {
        Self { steps }
    }

    /// Clones the pipeline and applies validated option overrides to targeted steps.
    pub fn with_option_overrides(
        &self,
        registry: &ToolRegistry,
        overrides: &[RecipeOverride],
    ) -> ToolResult<Self> {
        let mut steps = self.steps.clone();
        if overrides.is_empty() {
            return Ok(Self { steps });
        }

        let mut resolved = Vec::with_capacity(steps.len());
        for step in &steps {
            let tool = registry
                .get(&step.tool_id)
                .ok_or_else(|| ToolError::UnknownTool(step.tool_id.clone()))?;
            resolved.push((tool.id(), tool.options_schema()));
        }

        for ov in overrides {
            let target_indices: Vec<usize> = match &ov.target {
                OverrideTarget::StepIndex(step_num) => {
                    if *step_num == 0 || *step_num > steps.len() {
                        return Err(ToolError::InvalidInput(format!(
                            "recipe override step index {step_num} out of range (pipeline has {} step(s))",
                            steps.len()
                        )));
                    }
                    vec![step_num - 1]
                }
                OverrideTarget::ToolId(target_id) => {
                    let canonical = registry.get(target_id).map(|t| t.id());
                    let matched: Vec<usize> = resolved
                        .iter()
                        .enumerate()
                        .filter(|(idx, (canon_id, _))| {
                            steps[*idx].tool_id == *target_id
                                || *canon_id == target_id.as_str()
                                || canonical.is_some_and(|c| c == *canon_id)
                        })
                        .map(|(idx, _)| idx)
                        .collect();
                    if matched.is_empty() {
                        return Err(ToolError::InvalidInput(format!(
                            "recipe override target tool `{target_id}` is not present in pipeline"
                        )));
                    }
                    matched
                }
                OverrideTarget::AnyUnique => {
                    let matched: Vec<usize> = resolved
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, schema))| schema.iter().any(|s| s.key == ov.key))
                        .map(|(idx, _)| idx)
                        .collect();
                    match matched.len() {
                        0 => {
                            return Err(ToolError::InvalidOption {
                                key: ov.key.clone(),
                                reason: "no step in pipeline declares this option".to_owned(),
                            });
                        }
                        1 => matched,
                        n => {
                            let names: Vec<String> = matched
                                .iter()
                                .map(|&i| format!("#{} (`{}`)", i + 1, resolved[i].0))
                                .collect();
                            return Err(ToolError::InvalidOption {
                                key: ov.key.clone(),
                                reason: format!(
                                    "ambiguous option `{}` declared by {} steps ({}); qualify with `<step>.{}` or `<tool-id>.{}`",
                                    ov.key,
                                    n,
                                    names.join(", "),
                                    ov.key,
                                    ov.key
                                ),
                            });
                        }
                    }
                }
            };

            for idx in target_indices {
                let (canon_id, schema) = &resolved[idx];
                let spec = schema.iter().find(|s| s.key == ov.key).ok_or_else(|| {
                    let known: Vec<&str> = schema.iter().map(|s| s.key).collect();
                    ToolError::InvalidOption {
                        key: ov.key.clone(),
                        reason: if known.is_empty() {
                            format!("step #{} (`{canon_id}`) takes no options", idx + 1)
                        } else {
                            format!(
                                "unknown option for step #{} (`{canon_id}`) (available: {})",
                                idx + 1,
                                known.join(", ")
                            )
                        },
                    }
                })?;
                let _ = spec.parse_raw(&ov.value)?;

                if let Some((_, existing)) = steps[idx]
                    .raw_options
                    .iter_mut()
                    .find(|(k, _)| k == &ov.key)
                {
                    *existing = ov.value.clone();
                } else {
                    steps[idx]
                        .raw_options
                        .push((ov.key.clone(), ov.value.clone()));
                }
            }
        }

        Ok(Self { steps })
    }

    /// Executes all steps sequentially and captures intermediate step outputs for inspection.
    pub fn execute(
        &self,
        registry: &ToolRegistry,
        initial_input: &ToolInput,
        cancel: &CancellationToken,
    ) -> ToolResult<PipelineReport> {
        self.execute_with_trace(registry, initial_input, cancel, true)
    }

    /// Executes all steps sequentially, optionally skipping intermediate output cloning
    /// (recommended for CLI/MCP runs on large payloads).
    pub fn execute_with_trace(
        &self,
        registry: &ToolRegistry,
        initial_input: &ToolInput,
        cancel: &CancellationToken,
        capture_step_outputs: bool,
    ) -> ToolResult<PipelineReport> {
        self.execute_with_progress(
            registry,
            initial_input,
            cancel,
            capture_step_outputs,
            |_| {},
        )
    }

    /// Reports the one-based step number just before each tool starts.
    pub fn execute_with_progress(
        &self,
        registry: &ToolRegistry,
        initial_input: &ToolInput,
        cancel: &CancellationToken,
        capture_step_outputs: bool,
        mut on_step: impl FnMut(usize),
    ) -> ToolResult<PipelineReport> {
        let total_start = Instant::now();
        if self.steps.is_empty() {
            cancel.check()?;
            return Ok(PipelineReport {
                final_output: ToolOutput::text(initial_input.try_to_text()?),
                steps: Vec::new(),
                total_duration_us: total_start.elapsed().as_micros(),
            });
        }

        let mut previous: Option<ToolOutput> = None;
        let mut last_output: Option<ToolOutput> = None;
        let mut traces = Vec::with_capacity(self.steps.len());
        let last_idx = self.steps.len() - 1;

        for (idx, step) in self.steps.iter().enumerate() {
            cancel.check()?;
            let step_num = idx + 1;
            on_step(step_num);
            let tool = registry
                .get(&step.tool_id)
                .ok_or_else(|| ToolError::UnknownTool(step.tool_id.clone()))?;

            let schema = tool.options_schema();
            let pairs: Vec<(&str, &str)> = step
                .raw_options
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let opts =
                ToolOptions::from_pairs(&schema, pairs).map_err(|err| ToolError::PipelineStep {
                    step: step_num,
                    tool: tool.id().to_owned(),
                    source: Box::new(err),
                })?;

            let input_encoding = opts.get_str("input_encoding", "auto");
            let owned_input;
            let step_input = if input_encoding == "previous-binary" {
                let attachment = previous.take().and_then(|out| out.binary).ok_or_else(|| {
                    ToolError::PipelineStep {
                        step: step_num,
                        tool: tool.id().to_owned(),
                        source: Box::new(ToolError::InvalidInput(
                            "previous step has no binary attachment".into(),
                        )),
                    }
                })?;
                owned_input = ToolInput::Bytes(attachment.bytes);
                &owned_input
            } else if let Some(out) = previous.take() {
                if tool.accepts_binary_input() && input_encoding == "auto" {
                    if let Some(attachment) = out.binary {
                        owned_input = ToolInput::Bytes(attachment.bytes);
                    } else {
                        owned_input = ToolInput::Text(out.text);
                    }
                } else {
                    owned_input = ToolInput::Text(out.text);
                }
                &owned_input
            } else {
                initial_input
            };
            let step_start = Instant::now();
            let out = tool
                .execute(step_input, &opts, cancel)
                .map_err(|err| match err {
                    ToolError::Cancelled => ToolError::Cancelled,
                    other => ToolError::PipelineStep {
                        step: step_num,
                        tool: tool.id().to_owned(),
                        source: Box::new(other),
                    },
                })?;
            let duration_us = step_start.elapsed().as_micros();

            let output_bytes = out
                .text
                .len()
                .max(out.binary.as_ref().map_or(0, |b| b.bytes.len()));
            let captured = if capture_step_outputs {
                if out.text.len() > 64 * 1024 {
                    let mut end = 64 * 1024;
                    while !out.text.is_char_boundary(end) {
                        end -= 1;
                    }
                    format!("{}…", &out.text[..end])
                } else {
                    out.text.clone()
                }
            } else {
                String::new()
            };
            traces.push(StepTrace {
                step: step_num,
                tool_id: tool.id().to_owned(),
                duration_us,
                output_bytes,
                output_text: captured,
            });

            if idx < last_idx {
                previous = Some(out);
            } else {
                last_output = Some(out);
            }
        }

        Ok(PipelineReport {
            final_output: last_output.unwrap_or_else(|| ToolOutput::text(String::new())),
            steps: traces,
            total_duration_us: total_start.elapsed().as_micros(),
        })
    }
}

/// Splits a recipe specification on `|` characters that are not inside `'...'` or `"..."`.
fn split_unquoted_pipes(spec: &str) -> ToolResult<Vec<&str>> {
    let mut segments = Vec::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut start = 0usize;

    for (idx, ch) in spec.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && quote == Some('"') {
            escaped = true;
            continue;
        }
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None if ch == '|' => {
                segments.push(&spec[start..idx]);
                start = idx + 1;
            }
            None => {}
        }
    }

    if let Some(q) = quote {
        return Err(ToolError::InvalidInput(format!(
            "unclosed quote `{q}` in pipeline specification"
        )));
    }
    segments.push(&spec[start..]);
    Ok(segments)
}

/// Shell-style tokenizer supporting `key="value with spaces"` and `key='a | b'`.
fn tokenize_step_args(segment: &str) -> ToolResult<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    let mut chars = segment.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else if ch == '\\' && q == '"' {
                    if let Some(next_ch) = chars.next() {
                        current.push(next_ch);
                    }
                } else {
                    current.push(ch);
                }
            }
            None => {
                if ch.is_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                } else if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                    in_token = true;
                } else {
                    current.push(ch);
                    in_token = true;
                }
            }
        }
    }

    if let Some(q) = quote {
        return Err(ToolError::InvalidInput(format!(
            "unclosed quote `{q}` in pipeline step `{segment}`"
        )));
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

/// Formats step options into a quote-safe `key=value` string compatible with [`Pipeline::parse`].
fn format_step_options(options: &[(String, String)]) -> String {
    options
        .iter()
        .map(|(k, v)| {
            if v.is_empty()
                || v.contains(char::is_whitespace)
                || v.contains('|')
                || v.contains('\'')
                || v.contains('"')
            {
                let escaped = v.replace('\\', "\\\\").replace('"', "\\\"");
                format!("{k}=\"{escaped}\"")
            } else {
                format!("{k}={v}")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const MAX_PROJECT_RECIPES: usize = 100;
const MAX_RECIPE_FILE_BYTES: u64 = 256 * 1024;

/// Validated, secret-sanitized project recipe discovered from `<root>/.ferkit/recipes/*.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectRecipe {
    pub name: String,
    pub path: PathBuf,
    pub steps: Vec<String>,
    pub step_args: Vec<String>,
    pub recipe_expr: String,
}

#[derive(Deserialize)]
struct RawProjectRecipe {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    steps: Option<Vec<String>>,
    #[serde(default)]
    step_args: Option<Vec<String>>,
    #[serde(default)]
    recipe: Option<String>,
}

/// Discovers validated, secret-stripped `.ferkit/recipes/*.json` files under `root`.
/// Caps discovery at 100 files and 256 KiB per file; silently skips malformed files or unknown tools.
pub fn discover_project_recipes(root: &Path, registry: &ToolRegistry) -> Vec<ProjectRecipe> {
    let ferkit_dir = root.join(".ferkit");
    if !fs::symlink_metadata(&ferkit_dir).is_ok_and(|meta| meta.is_dir()) {
        return Vec::new();
    }
    let recipes_dir = ferkit_dir.join("recipes");
    if !fs::symlink_metadata(&recipes_dir).is_ok_and(|meta| meta.is_dir()) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&recipes_dir) else {
        return Vec::new();
    };

    let mut candidate_paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let is_json = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if !is_json {
                return None;
            }
            let meta = fs::symlink_metadata(&path).ok()?;
            if !meta.is_file() {
                return None;
            }
            Some(path)
        })
        .collect();
    candidate_paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    candidate_paths.truncate(MAX_PROJECT_RECIPES);

    candidate_paths
        .into_iter()
        .filter_map(|path| load_project_recipe(&path, registry))
        .collect()
}

fn load_project_recipe(path: &Path, registry: &ToolRegistry) -> Option<ProjectRecipe> {
    let file = fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_RECIPE_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() as u64 > MAX_RECIPE_FILE_BYTES {
        return None;
    }

    let raw: RawProjectRecipe = serde_json::from_slice(&buf).ok()?;
    let parsed_steps = if let Some(step_ids) = raw.steps {
        if step_ids.is_empty() {
            return None;
        }
        let raw_args = raw.step_args.unwrap_or_default();
        let mut steps = Vec::with_capacity(step_ids.len());
        for (idx, step_id) in step_ids.into_iter().enumerate() {
            let trimmed_id = step_id.trim();
            if trimmed_id.is_empty() {
                return None;
            }
            let arg_str = raw_args.get(idx).map(String::as_str).unwrap_or("");
            let raw_options = Pipeline::parse_step_options(arg_str).ok()?;
            steps.push(PipelineStep {
                tool_id: trimmed_id.to_owned(),
                raw_options,
            });
        }
        steps
    } else {
        let recipe_str = raw.recipe?;
        Pipeline::parse(&recipe_str).ok()?.steps
    };

    if parsed_steps.is_empty() {
        return None;
    }

    let mut clean_steps = Vec::with_capacity(parsed_steps.len());
    let mut step_ids = Vec::with_capacity(parsed_steps.len());
    let mut clean_args = Vec::with_capacity(parsed_steps.len());

    for step in parsed_steps {
        let tool = registry.get(&step.tool_id)?;
        let schema = tool.options_schema();
        let sanitized_opts: Vec<(String, String)> = step
            .raw_options
            .into_iter()
            .filter(|(k, _)| !schema.iter().any(|spec| spec.key == k && spec.secret))
            .collect();
        let canonical_id = tool.id().to_owned();
        let formatted_args = format_step_options(&sanitized_opts);
        step_ids.push(canonical_id.clone());
        clean_args.push(formatted_args);
        clean_steps.push(PipelineStep {
            tool_id: canonical_id,
            raw_options: sanitized_opts,
        });
    }

    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("recipe")
        .to_owned();
    let name = raw
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or(fallback_name);
    let recipe_expr = Pipeline::from_steps(clean_steps).to_recipe_string();

    Some(ProjectRecipe {
        name,
        path: path.to_path_buf(),
        steps: step_ids,
        step_args: clean_args,
        recipe_expr,
    })
}
