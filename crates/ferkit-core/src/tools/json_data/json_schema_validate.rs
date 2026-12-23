//! Offline JSON Schema validator (`json-schema-validate`), powered by the `jsonschema` crate.
//!
//! Supports JSON Schema Draft 4 / 6 / 7 / 2019-09 / 2020-12 (auto-detected from `$schema`) and
//! never fetches remote references: the validator is built with an offline retriever.

use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::extract_pair;

/// Validates a JSON document (left pane) against a JSON Schema (right pane).
pub struct JsonSchemaValidateTool;

impl Tool for JsonSchemaValidateTool {
    fn id(&self) -> &'static str {
        "json-schema-validate"
    }

    fn name(&self) -> &'static str {
        "JSON Schema Validator"
    }

    fn summary(&self) -> &'static str {
        "Validate a JSON instance (left) against a JSON Schema Draft 2020-12 / Draft-07 document (right)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["schema-validate", "json-validate", "jsv"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "json", "schema", "validate", "draft-07", "2020-12", "linter",
        ]
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("JSON Document", "JSON Schema", "Validation Report")
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::bool_opt(
                "check_format",
                "Validate Formats",
                "Check `format` assertions (`email`, `uri`, `uuid`, `ipv4`, `ipv6`, `date`, `date-time`, `hostname`)",
                true,
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "Human-readable report or structured JSON",
                vec!["report", "json"],
                "report",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("json"), Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("{\n  \"id\": \"usr_42\",\n  \"email\": \"dev@ferkit.dev\",\n  \"age\": 28,\n  \"roles\": [\"admin\", \"dev\"]\n}", "{\n  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",\n  \"type\": \"object\",\n  \"required\": [\"id\", \"email\"],\n  \"properties\": {\n    \"id\": { \"type\": \"string\", \"minLength\": 3 },\n    \"email\": { \"type\": \"string\", \"format\": \"email\" },\n    \"age\": { \"type\": \"integer\", \"minimum\": 0 },\n    \"roles\": { \"type\": \"array\", \"items\": { \"type\": \"string\" }, \"uniqueItems\": true }\n  },\n  \"additionalProperties\": false\n}"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let (instance_raw, schema_raw) = extract_pair(input)?;
        let instance: Value = serde_json::from_str(&instance_raw)
            .map_err(|e| ToolError::InvalidInput(format!("JSON instance parse error: {e}")))?;
        let schema: Value = serde_json::from_str(&schema_raw)
            .map_err(|e| ToolError::InvalidInput(format!("JSON Schema parse error: {e}")))?;

        let check_format = options.get_bool("check_format", true);
        let output = options.get_str("output", "report");
        cancel.check()?;

        let validator = offline_validator(&schema, check_format)?;
        let mut errors = Vec::new();
        for error in validator.iter_errors(&instance) {
            cancel.check()?;
            errors.push(ValidationIssue {
                path: format_instance_path(error.instance_path()),
                keyword: error.kind().keyword().to_owned(),
                message: error.to_string(),
            });
        }

        let valid = errors.is_empty();
        let structured = json!({
            "valid": valid,
            "error_count": errors.len(),
            "errors": errors,
        });

        let text = match output {
            "json" => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "report" => {
                if valid {
                    "VALID: JSON document conforms to the schema (0 errors).".to_owned()
                } else {
                    let mut lines = vec![
                        format!("INVALID: {} validation error(s) found:", errors.len()),
                        String::new(),
                    ];
                    for (i, err) in errors.iter().enumerate() {
                        lines.push(format!(
                            "{}. [{}] {} ({})",
                            i + 1,
                            err.path,
                            err.message,
                            err.keyword
                        ));
                    }
                    lines.join("\n")
                }
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "output".to_owned(),
                    reason: format!("unsupported output `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(text, structured))
    }
}

#[derive(serde::Serialize)]
struct ValidationIssue {
    path: String,
    keyword: String,
    message: String,
}

/// Renders a `jsonschema` instance location (JSON Pointer segments) as a JSONPath-like
/// `$` path (e.g. `$`, `$.email`, `$.roles[0]`), matching the tool's historical output.
fn format_instance_path(location: &jsonschema::paths::Location) -> String {
    use jsonschema::paths::LocationSegment;

    let mut path = String::from("$");
    for segment in location.iter() {
        match segment {
            LocationSegment::Property(property) => {
                path.push('.');
                path.push_str(&property);
            }
            LocationSegment::Index(index) => {
                path.push('[');
                path.push_str(&index.to_string());
                path.push(']');
            }
        }
    }
    path
}

pub(super) fn offline_validator(
    schema: &Value,
    check_format: bool,
) -> ToolResult<jsonschema::Validator> {
    // `offline()` refuses to retrieve any external reference (`http(s)://`, `file://`, ...),
    // while in-schema resources (`$id`, `$defs`, `$anchor`, `$dynamicRef`) still resolve.
    // Draft is auto-detected from `$schema` (defaulting to Draft 2020-12).
    jsonschema::options()
            .offline()
            .should_validate_formats(check_format)
            // Non-standard alias historically accepted by this tool alongside `uri`.
            .with_format("url", |value: &str| url::Url::parse(value).is_ok())
            .build(schema)
            .map_err(|e| ToolError::InvalidInput(format!("JSON Schema error: {e}")))
}
