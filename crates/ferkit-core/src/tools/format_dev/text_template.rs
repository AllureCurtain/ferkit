//! Bounded MiniJinja text template renderer with JSON context data.

use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use minijinja::{AutoEscape, Environment, UndefinedBehavior, Value};
use std::io::{self, Write};

/// Tool for rendering MiniJinja templates with JSON data under strict fuel and size limits.
pub struct TextTemplateTool;

impl Tool for TextTemplateTool {
    fn id(&self) -> &'static str {
        "text-template"
    }
    fn name(&self) -> &'static str {
        "Text Template Renderer"
    }
    fn summary(&self) -> &'static str {
        "Render MiniJinja templates with JSON data and bounded output"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["jinja", "template", "render", "json", "html", "batch"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::bool_opt(
                "strict",
                "Strict Variables",
                "Report missing variables",
                true,
            ),
            OptionSpec::bool_opt(
                "html_escape",
                "Escape HTML",
                "Escape HTML special characters in interpolated values",
                false,
            ),
            OptionSpec::bool_opt("batch", "Batch", "Render once per JSON array item", false),
            OptionSpec::int_opt(
                "fuel",
                "Fuel",
                "Maximum execution fuel across all renders",
                100000,
                Some(1),
                Some(10000000),
            ),
            OptionSpec::int_opt(
                "max_depth",
                "Depth Limit",
                "Maximum template recursion",
                32,
                Some(1),
                Some(100),
            ),
            OptionSpec::int_opt(
                "max_bytes",
                "Output Byte Limit",
                "Maximum combined output bytes",
                1048576,
                Some(1),
                Some(16777216),
            ),
        ]
    }
    fn is_two_pane(&self) -> bool {
        true
    }
    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("Template", "JSON data", "Rendered text")
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("Hello {{ name }}", r#"{"name":"FerKit"}"#))
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (template, data) = crate::tools::util::extract_pair(input)?;
        let batch = options.get_bool("batch", false);
        let items: Vec<Value> = if batch {
            serde_json::from_str(&data).map_err(invalid)?
        } else {
            vec![serde_json::from_str(&data).map_err(invalid)?]
        };
        let mut env = Environment::new();
        if options.get_bool("strict", true) {
            env.set_undefined_behavior(UndefinedBehavior::Strict);
        }
        if options.get_bool("html_escape", false) {
            env.set_auto_escape_callback(|_| AutoEscape::Html);
        }
        let fuel = options.get_i64("fuel", 100000).clamp(1, 10000000) as u64;
        if items.len() as u64 > fuel {
            return Err(invalid("Batch exceeds fuel limit"));
        }
        env.set_fuel(Some(fuel / (items.len().max(1) as u64)));
        env.set_recursion_limit(options.get_i64("max_depth", 32).clamp(1, 100) as usize);
        let template = env.template_from_str(&template).map_err(invalid)?;
        let mut writer = LimitedOutput {
            bytes: Vec::new(),
            limit: options.get_i64("max_bytes", 1048576).clamp(1, 16777216) as usize,
            cancel,
        };
        let count = items.len();
        for (i, item) in items.into_iter().enumerate() {
            cancel.check()?;
            if i > 0 {
                writer.write_all(b"\n").map_err(invalid)?;
            }
            let result = template.render_captured_to(item, &mut writer);
            cancel.check()?;
            result.map_err(|e| {
                invalid(format!(
                    "Record {}, line {}: {e}",
                    i + 1,
                    e.line().unwrap_or(1)
                ))
            })?;
        }
        let text = String::from_utf8(writer.bytes).map_err(invalid)?;
        let summary = serde_json::json!({"records":count,"bytes":text.len()});
        Ok(ToolOutput::with_structured(text, summary))
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
struct LimitedOutput<'a> {
    bytes: Vec<u8>,
    limit: usize,
    cancel: &'a CancellationToken,
}
impl Write for LimitedOutput<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::other("Cancelled"));
        }
        if data.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other("Template output exceeds max_bytes"));
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
