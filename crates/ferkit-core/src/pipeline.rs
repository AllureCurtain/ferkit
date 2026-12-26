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
    /// Canonical tool identifier or alias invoked by this step.
    pub tool_id: String,
    /// Raw `key=value` option pairs supplied for this step.
    pub raw_options: Vec<(String, String)>,
}

/// Target selector for a [`RecipeOverride`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
    /// Selector identifying which step(s) in the pipeline receive this override.
    pub target: OverrideTarget,
    /// Option key name to set or replace.
    pub key: String,
    /// Raw string value parsed against the target step's option schema.
    pub value: String,
}

impl RecipeOverride {
    /// Parses `key=val`, `1.key=val`, or `tool-id.key=val` into a [`RecipeOverride`].
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if `spec` lacks `=`, has an empty key or target, or
    /// specifies an invalid or zero 1-based step index.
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

/// Controls whether intermediate per-step text outputs are captured in [`StepTrace::output_text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepCapture {
    /// Capture up to 64 KiB of each step's intermediate text output for visual inspection.
    #[default]
    Capture,
    /// Skip cloning intermediate outputs (recommended for CLI/MCP runs on large payloads).
    Skip,
}

// Keep callers using the original capture_step_outputs flag source-compatible.
impl From<bool> for StepCapture {
    fn from(capture_step_outputs: bool) -> Self {
        if capture_step_outputs {
            Self::Capture
        } else {
            Self::Skip
        }
    }
}

/// Execution timing and output trace for a single step.
#[derive(Debug, Clone, Serialize)]
pub struct StepTrace {
    /// 1-based index of this step in the pipeline.
    pub step: usize,
    /// Canonical identifier of the tool executed at this step.
    pub tool_id: String,
    /// Wall-clock execution duration of this step in microseconds.
    pub duration_us: u128,
    /// Byte length of the step's text or binary output (whichever is larger).
    pub output_bytes: usize,
    /// Captures the intermediate output produced by this step when requested by the GPUI
    /// Visual Pipeline Composer; empty when [`StepCapture::Skip`] is passed.
    #[serde(skip_serializing)]
    pub output_text: String,
}

/// Result of running a complete multi-tool pipeline.
#[derive(Debug, Clone, Serialize)]
pub struct PipelineReport {
    /// Output produced by the final step of the pipeline.
    pub final_output: ToolOutput,
    /// Per-step timing and output traces in execution order.
    pub steps: Vec<StepTrace>,
    /// Total wall-clock duration across the entire pipeline run in microseconds.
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
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if quotes are unclosed, any step argument is not in
    /// `key=value` form, or the expression contains no steps.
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

    /// Parses only the `key=value` option string of a single step (used by GPUI's per-step option
    /// input), supporting shell quotes such as `filter='.items[] | .id' sort_keys=true`.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if quotes are unclosed, an argument lacks `=`, or an
    /// option key is empty.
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

    /// Returns the ordered slice of steps in this pipeline.
    #[must_use]
    pub fn steps(&self) -> &[PipelineStep] {
        &self.steps
    }

    /// Formats a pipeline back into a shell-safe `ferkit pipe` recipe string
    /// (e.g. `url-decode | base64-decode | json-query filter=".roles | .[1]"`).
    #[must_use]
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

    /// Creates a `Pipeline` directly from structured `PipelineStep` items (used by GPUI Recipe
    /// Composer).
    #[must_use]
    pub fn from_steps(steps: Vec<PipelineStep>) -> Self {
        Self { steps }
    }

    /// Clones the pipeline and applies validated option overrides to targeted steps.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::UnknownTool`] if a pipeline step references an unregistered tool,
    /// [`ToolError::InvalidInput`] if a step index or target tool is out of range/missing, or
    /// [`ToolError::InvalidOption`] if an override key is unknown, ambiguous, or has an invalid
    /// value.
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
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::Cancelled`] if `cancel` is triggered, [`ToolError::UnknownTool`] if a
    /// step tool is not registered, [`ToolError::InvalidInput`] if an empty pipeline receives
    /// non-UTF-8 binary input, or [`ToolError::PipelineStep`] wrapping any step option/execution
    /// failure.
    pub fn execute(
        &self,
        registry: &ToolRegistry,
        initial_input: &ToolInput,
        cancel: &CancellationToken,
    ) -> ToolResult<PipelineReport> {
        self.execute_with_trace(registry, initial_input, cancel, StepCapture::Capture)
    }

    /// Executes all steps sequentially, controlled by `capture` to optionally skip intermediate
    /// output cloning (recommended for CLI/MCP runs on large payloads).
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::Cancelled`] if `cancel` is triggered, [`ToolError::UnknownTool`] if a
    /// step tool is not registered, [`ToolError::InvalidInput`] if an empty pipeline receives
    /// non-UTF-8 binary input, or [`ToolError::PipelineStep`] wrapping any step option/execution
    /// failure.
    pub fn execute_with_trace(
        &self,
        registry: &ToolRegistry,
        initial_input: &ToolInput,
        cancel: &CancellationToken,
        capture: impl Into<StepCapture>,
    ) -> ToolResult<PipelineReport> {
        self.execute_with_progress(registry, initial_input, cancel, capture, |_| {})
    }

    /// Reports the one-based step number just before each tool starts.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::Cancelled`] if `cancel` is triggered, [`ToolError::UnknownTool`] if a
    /// step tool is not registered, [`ToolError::InvalidInput`] if an empty pipeline receives
    /// non-UTF-8 binary input, or [`ToolError::PipelineStep`] wrapping any step option/execution
    /// failure.
    pub fn execute_with_progress(
        &self,
        registry: &ToolRegistry,
        initial_input: &ToolInput,
        cancel: &CancellationToken,
        capture: impl Into<StepCapture>,
        mut on_step: impl FnMut(usize),
    ) -> ToolResult<PipelineReport> {
        let capture = capture.into();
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
            let captured = if capture == StepCapture::Capture {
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

/// Declares the expected input shape for a project recipe contract.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecipeInputSpec {
    /// Input kind identifier (for example `text`, `pair`, or `file`).
    #[serde(default)]
    pub kind: String,
    /// Optional human-readable description of the expected input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional description of the left input pane for two-pane recipes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<String>,
    /// Optional description of the right input pane for two-pane recipes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<String>,
}

/// Deterministic gate assertion evaluated against a pipeline's final output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeAssertion {
    /// Short display name identifying this assertion.
    pub name: String,
    /// Expression evaluated against the pipeline output (jq syntax when `json-data` is enabled).
    pub expr: String,
    /// Optional custom failure message shown when the assertion does not pass.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Outcome of evaluating a single [`RecipeAssertion`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssertionResult {
    /// Display name of the evaluated assertion.
    pub name: String,
    /// Normalized assertion expression that was evaluated.
    pub expr: String,
    /// Whether the assertion evaluated to a truthy verdict.
    pub passed: bool,
    /// Concrete JSON value produced by evaluating `expr`.
    pub actual: serde_json::Value,
    /// Optional custom message carried over from [`RecipeAssertion::message`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Aggregate gate verdict across all assertions on a pipeline run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateReport {
    /// `true` if every assertion in [`Self::results`] passed.
    pub passed: bool,
    /// Individual evaluation outcomes in declaration order.
    pub results: Vec<AssertionResult>,
}

/// Validated, secret-sanitized project recipe discovered from `<root>/.ferkit/recipes/*.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectRecipe {
    /// Display name of the recipe (defaults to the JSON file stem).
    pub name: String,
    /// Filesystem path to the discovered recipe JSON file.
    pub path: PathBuf,
    /// Canonical tool identifiers for each step in execution order.
    pub steps: Vec<String>,
    /// Secret-stripped formatted option strings aligned with [`Self::steps`].
    pub step_args: Vec<String>,
    /// Full shell-safe pipe expression reconstructed from the sanitized steps.
    pub recipe_expr: String,
    /// Optional summary describing what the recipe does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional guidance explaining when to run this recipe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    /// Optional input contract expected by the recipe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<RecipeInputSpec>,
    /// Optional deterministic gate assertions attached to the recipe.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assertions: Vec<RecipeAssertion>,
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
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    when_to_use: Option<String>,
    #[serde(default)]
    inputs: Option<RecipeInputSpec>,
    #[serde(default, alias = "assertions")]
    assert: Vec<RecipeAssertion>,
}

/// Parses an inline CLI/MCP assertion spec in either `expr` or `name:expr` form.
///
/// # Errors
///
/// Returns [`ToolError::InvalidInput`] if `spec` is empty or whitespace-only.
pub fn parse_inline_assertion(spec: &str) -> ToolResult<RecipeAssertion> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput(
            "assertion expression cannot be empty".to_owned(),
        ));
    }
    if let Some((lhs, rhs)) = trimmed.split_once(':') {
        let candidate_name = lhs.trim();
        let candidate_expr = rhs.trim();
        let is_slug_name = !candidate_name.is_empty()
            && candidate_name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            && candidate_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        if is_slug_name && !candidate_expr.is_empty() {
            return Ok(RecipeAssertion {
                name: candidate_name.to_owned(),
                expr: candidate_expr.to_owned(),
                message: None,
            });
        }
    }
    Ok(RecipeAssertion {
        name: trimmed.to_owned(),
        expr: trimmed.to_owned(),
        message: None,
    })
}

/// Evaluates deterministic gate assertions against a pipeline's final [`ToolOutput`].
///
/// # Errors
///
/// Returns [`ToolError::InvalidInput`] if an assertion expression is empty or fails to parse/
/// compile, or [`ToolError::Execution`] if JSON conversion or jq evaluation fails at runtime.
pub fn evaluate_assertions(
    output: &ToolOutput,
    assertions: &[RecipeAssertion],
) -> ToolResult<GateReport> {
    let input_value = derive_assertion_input(output);
    let mut results = Vec::with_capacity(assertions.len());
    for assertion in assertions {
        let expr = assertion.expr.trim();
        if expr.is_empty() {
            return Err(ToolError::InvalidInput(format!(
                "assertion `{}` has an empty expression",
                assertion.name
            )));
        }
        let (passed, actual) = eval_assertion_expr(&input_value, &assertion.name, expr)?;
        results.push(AssertionResult {
            name: assertion.name.clone(),
            expr: expr.to_owned(),
            passed,
            actual,
            message: assertion.message.clone(),
        });
    }
    let passed = results.iter().all(|r| r.passed);
    Ok(GateReport { passed, results })
}

fn derive_assertion_input(output: &ToolOutput) -> serde_json::Value {
    if let Some(structured) = &output.structured {
        return structured.clone();
    }
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&output.text) {
        return parsed;
    }
    serde_json::Value::String(output.text.clone())
}

fn is_jq_truthy(val: &serde_json::Value) -> bool {
    !matches!(
        val,
        serde_json::Value::Bool(false) | serde_json::Value::Null
    )
}

#[cfg(feature = "json-data")]
fn eval_assertion_expr(
    input_value: &serde_json::Value,
    name: &str,
    expr: &str,
) -> ToolResult<(bool, serde_json::Value)> {
    use jaq_core::load::{Arena, File, Loader};
    use jaq_core::{data, unwrap_valr, Compiler, Ctx, Vars};
    use jaq_json::Val;

    let raw_json = serde_json::to_string(input_value)
        .map_err(|e| ToolError::Execution(format!("assertion JSON serialize error: {e}")))?;
    let jaq_input: Val = serde_json::from_str(&raw_json)
        .map_err(|e| ToolError::Execution(format!("assertion jaq input error: {e}")))?;

    let arena = Arena::default();
    let defs = jaq_core::defs()
        .chain(jaq_std::defs())
        .chain(jaq_json::defs());
    let loader = Loader::new(defs);
    let modules = loader
        .load(
            &arena,
            File {
                path: (),
                code: expr,
            },
        )
        .map_err(|errs| {
            ToolError::InvalidInput(format!(
                "invalid jq syntax in assertion `{name}` (`{expr}`): {errs:?}"
            ))
        })?;

    let funs = jaq_core::funs()
        .chain(jaq_std::funs())
        .chain(jaq_json::funs());
    let filter = Compiler::default()
        .with_funs(funs)
        .compile(modules)
        .map_err(|errs| {
            ToolError::InvalidInput(format!(
                "invalid jq expression in assertion `{name}` (`{expr}`): {errs:?}"
            ))
        })?;

    let ctx = Ctx::<data::JustLut<Val>>::new(&filter.lut, Vars::new([]));
    let mut outputs = Vec::new();
    for item in filter.id.run((ctx, jaq_input)).map(unwrap_valr) {
        let val = item.map_err(|e| {
            ToolError::Execution(format!("assertion `{name}` (`{expr}`) runtime error: {e}"))
        })?;
        outputs.push(jaq_val_to_serde(&val));
    }

    match outputs.len() {
        0 => Ok((false, serde_json::Value::Null)),
        1 => {
            let val = outputs
                .into_iter()
                .next()
                .unwrap_or(serde_json::Value::Null);
            Ok((is_jq_truthy(&val), val))
        }
        _ => {
            let passed = outputs.iter().all(is_jq_truthy);
            Ok((passed, serde_json::Value::Array(outputs)))
        }
    }
}

#[cfg(feature = "json-data")]
fn jaq_val_to_serde(val: &jaq_json::Val) -> serde_json::Value {
    use jaq_json::Val;
    match val {
        Val::Null => serde_json::Value::Null,
        Val::Bool(b) => serde_json::Value::Bool(*b),
        Val::Num(n) => {
            let s = n.to_string();
            serde_json::from_str::<serde_json::Value>(&s).unwrap_or(serde_json::Value::String(s))
        }
        Val::TStr(bytes) | Val::BStr(bytes) => {
            serde_json::Value::String(String::from_utf8_lossy(bytes).into_owned())
        }
        Val::Arr(items) => serde_json::Value::Array(items.iter().map(jaq_val_to_serde).collect()),
        Val::Obj(map) => {
            let mut obj = serde_json::Map::with_capacity(map.len());
            for (k, v) in map.iter() {
                let key = match k {
                    Val::TStr(b) | Val::BStr(b) => String::from_utf8_lossy(b).into_owned(),
                    other => other.to_string(),
                };
                obj.insert(key, jaq_val_to_serde(v));
            }
            serde_json::Value::Object(obj)
        }
    }
}

#[cfg(not(feature = "json-data"))]
fn eval_assertion_expr(
    input_value: &serde_json::Value,
    name: &str,
    expr: &str,
) -> ToolResult<(bool, serde_json::Value)> {
    let trimmed = expr.trim();
    if let Some((lhs, rhs)) = split_logical_op(trimmed, " or ") {
        let (lp, lv) = eval_assertion_expr(input_value, name, lhs)?;
        if lp {
            return Ok((true, lv));
        }
        return eval_assertion_expr(input_value, name, rhs);
    }
    if let Some((lhs, rhs)) = split_logical_op(trimmed, " and ") {
        let (lp, _) = eval_assertion_expr(input_value, name, lhs)?;
        if !lp {
            return Ok((false, serde_json::Value::Bool(false)));
        }
        return eval_assertion_expr(input_value, name, rhs);
    }

    for op in ["==", "!=", "<=", ">=", "<", ">"] {
        if let Some((lhs, rhs)) = split_comparison_op(trimmed, op) {
            let left_val = resolve_fallback_lhs(input_value, lhs.trim(), name, trimmed)?;
            let right_val =
                serde_json::from_str::<serde_json::Value>(rhs.trim()).map_err(|_| {
                    ToolError::InvalidInput(format!(
                        "invalid literal `{}` in assertion `{name}` (`{trimmed}`)",
                        rhs.trim()
                    ))
                })?;
            let passed = match op {
                "==" => left_val == right_val,
                "!=" => left_val != right_val,
                "<=" | ">=" | "<" | ">" => {
                    let (Some(lf), Some(rf)) = (left_val.as_f64(), right_val.as_f64()) else {
                        return Ok((false, serde_json::Value::Bool(false)));
                    };
                    match op {
                        "<=" => lf <= rf,
                        ">=" => lf >= rf,
                        "<" => lf < rf,
                        ">" => lf > rf,
                        _ => false,
                    }
                }
                _ => false,
            };
            return Ok((passed, serde_json::Value::Bool(passed)));
        }
    }

    let val = resolve_fallback_lhs(input_value, trimmed, name, trimmed)?;
    Ok((is_jq_truthy(&val), val))
}

#[cfg(not(feature = "json-data"))]
fn split_logical_op<'a>(expr: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let mut in_quotes = false;
    let mut escaped = false;
    let bytes = expr.as_bytes();
    let nlen = needle.len();
    for (idx, ch) in expr.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes
            && idx + nlen <= bytes.len()
            && expr.is_char_boundary(idx + nlen)
            && &expr[idx..idx + nlen] == needle
        {
            return Some((&expr[..idx], &expr[idx + nlen..]));
        }
    }
    None
}

#[cfg(not(feature = "json-data"))]
fn split_comparison_op<'a>(expr: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    let mut in_quotes = false;
    let mut escaped = false;
    let bytes = expr.as_bytes();
    let olen = op.len();
    for (idx, ch) in expr.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if !in_quotes
            && idx + olen <= bytes.len()
            && expr.is_char_boundary(idx + olen)
            && &expr[idx..idx + olen] == op
        {
            // Avoid matching `<` or `>` inside `<=` / `>=`.
            if olen == 1 && bytes.get(idx + 1) == Some(&b'=') {
                continue;
            }
            return Some((&expr[..idx], &expr[idx + olen..]));
        }
    }
    None
}

#[cfg(not(feature = "json-data"))]
fn resolve_fallback_lhs(
    root: &serde_json::Value,
    lhs: &str,
    name: &str,
    full_expr: &str,
) -> ToolResult<serde_json::Value> {
    if lhs == "type" {
        let kind = match root {
            serde_json::Value::Null => "null",
            serde_json::Value::Bool(_) => "boolean",
            serde_json::Value::Number(_) => "number",
            serde_json::Value::String(_) => "string",
            serde_json::Value::Array(_) => "array",
            serde_json::Value::Object(_) => "object",
        };
        return Ok(serde_json::Value::String(kind.to_owned()));
    }
    if lhs == "." {
        return Ok(root.clone());
    }
    let Some(rest) = lhs.strip_prefix('.') else {
        return Err(ToolError::InvalidInput(format!(
            "unsupported assertion expression in `{name}` (`{full_expr}`); enable `json-data` feature for full jq syntax"
        )));
    };
    let mut current = root;
    for segment in rest.split('.') {
        if segment.is_empty()
            || !segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        {
            return Err(ToolError::InvalidInput(format!(
                "invalid field path `{lhs}` in assertion `{name}` (`{full_expr}`)"
            )));
        }
        current = current.get(segment).unwrap_or(&serde_json::Value::Null);
    }
    Ok(current.clone())
}

/// Discovers validated, secret-stripped `.ferkit/recipes/*.json` files under `root`.
/// Caps discovery at 100 files and 256 KiB per file; silently skips malformed files or unknown
/// tools.
#[must_use]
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

fn trim_optional_string(opt: Option<&str>) -> Option<String> {
    opt.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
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

    let mut clean_assertions = Vec::with_capacity(raw.assert.len());
    for assertion in raw.assert {
        let name = assertion.name.trim();
        let expr = assertion.expr.trim();
        if name.is_empty() || expr.is_empty() {
            return None;
        }
        clean_assertions.push(RecipeAssertion {
            name: name.to_owned(),
            expr: expr.to_owned(),
            message: trim_optional_string(assertion.message.as_deref()),
        });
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
    let name = trim_optional_string(raw.name.as_deref()).unwrap_or(fallback_name);
    let recipe_expr = Pipeline::from_steps(clean_steps).to_recipe_string();
    let inputs = raw.inputs.map(|spec| RecipeInputSpec {
        kind: spec.kind.trim().to_owned(),
        description: trim_optional_string(spec.description.as_deref()),
        left: trim_optional_string(spec.left.as_deref()),
        right: trim_optional_string(spec.right.as_deref()),
    });

    Some(ProjectRecipe {
        name,
        path: path.to_path_buf(),
        steps: step_ids,
        step_args: clean_args,
        recipe_expr,
        description: trim_optional_string(raw.description.as_deref()),
        when_to_use: trim_optional_string(raw.when_to_use.as_deref()),
        inputs,
        assertions: clean_assertions,
    })
}
