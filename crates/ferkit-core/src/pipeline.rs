//! Multi-step Recipe / Pipeline engine (`"url-decode | base64-decode | json-format"`).

use std::time::Instant;

use serde::Serialize;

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
                    let opts: Vec<String> = step
                        .raw_options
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
                        .collect();
                    format!("{} {}", step.tool_id, opts.join(" "))
                }
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

    /// Creates a `Pipeline` directly from structured `PipelineStep` items (used by GPUI Recipe Composer).
    pub fn from_steps(steps: Vec<PipelineStep>) -> Self {
        Self { steps }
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

            let owned_input;
            let step_input = if opts.get_str("input_encoding", "") == "previous-binary" {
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
                owned_input = ToolInput::Text(out.text);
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
