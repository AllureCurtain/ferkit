//! `.env` / Environment Variable Converter (`env-convert`).

use serde_json::{Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts `.env` files <-> JSON, YAML, POSIX `export`, or Docker `--env` with optional secret masking.
pub struct EnvConvertTool;

impl Tool for EnvConvertTool {
    fn id(&self) -> &'static str {
        "env-convert"
    }

    fn name(&self) -> &'static str {
        ".env / Config Converter"
    }

    fn summary(&self) -> &'static str {
        "Convert .env files <-> JSON, YAML, POSIX `export`, or Docker `--env` (with optional secret masking)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["dotenv", "env"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "env", "dotenv", "config", "export", "docker", "redact", "secret",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let mut env_lines = 0usize;
        for line in sample.lines().take(40) {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let stripped = t.strip_prefix("export ").unwrap_or(t).trim_start();
            if let Some((k, _)) = stripped.split_once('=') {
                let key = k.trim();
                if !key.is_empty()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                    && key.as_bytes()[0].is_ascii_uppercase()
                {
                    env_lines += 1;
                } else {
                    return Confidence::NONE;
                }
            } else {
                return Confidence::NONE;
            }
        }
        if env_lines >= 2 {
            Confidence::new(0.86)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "from",
                "Source Format",
                "Input format (`auto` detects .env vs JSON vs YAML)",
                vec!["auto", "dotenv", "json", "yaml"],
                "auto",
            ),
            OptionSpec::select_opt(
                "to",
                "Target Format",
                "Target environment output format",
                vec!["json", "dotenv", "yaml", "shell-export", "docker-args"],
                "json",
            ),
            OptionSpec::bool_opt(
                "mask_secrets",
                "Mask Secrets",
                "Redact values whose key contains SECRET, KEY, TOKEN, PASSWORD, or DSN",
                false,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        let in_lang = match options.get_str("from", "auto") {
            "yaml" => Some("yaml"),
            "toml" => Some("toml"),
            "json" => Some("json"),
            "dotenv" | "auto" => Some("bash"),
            _ => None,
        };
        let out_lang = match options.get_str("to", "json") {
            "yaml" => Some("yaml"),
            "toml" => Some("toml"),
            "json" => Some("json"),
            "dotenv" | "shell-export" | "docker-args" => Some("bash"),
            _ => None,
        };
        (in_lang, out_lang)
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("to", "json") {
            "dotenv" => "env",
            "shell-export" | "docker-args" => "sh",
            "yaml" => "yaml",
            "toml" => "toml",
            "json" => "json",
            _ => "txt",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("# FerKit Service Configuration\nAPP_ENV=production\nHTTP_PORT=8080\nDATABASE_URL=\"postgres://ferkit@localhost:5432/core\"\nSTRIPE_WEBHOOK_SECRET=whsec_live_example_12345"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        let from = options.get_str("from", "auto");
        let to = options.get_str("to", "json");
        let mask = options.get_bool("mask_secrets", false);

        let actual_from = if from == "auto" {
            if trimmed.starts_with('{') {
                "json"
            } else if looks_like_yaml_env(trimmed) {
                "yaml"
            } else {
                "dotenv"
            }
        } else {
            from
        };

        let mut pairs: Vec<(String, String)> = match actual_from {
            "dotenv" => parse_dotenv(trimmed)?,
            "json" => {
                let val: Value = serde_json::from_str(trimmed)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid JSON: {e}")))?;
                let mut flat = Vec::new();
                flatten_value_to_env("", &val, &mut flat);
                flat
            }
            "yaml" => {
                let val: Value = serde_yaml_ng::from_str(trimmed)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid YAML: {e}")))?;
                let mut flat = Vec::new();
                flatten_value_to_env("", &val, &mut flat);
                flat
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "from".to_owned(),
                    reason: format!("unsupported source `{other}`"),
                });
            }
        };

        if mask {
            for (k, v) in &mut pairs {
                let ku = k.to_ascii_uppercase();
                if [
                    "SECRET", "KEY", "TOKEN", "PASSWORD", "PASSWD", "PWD", "PRIVATE", "DSN",
                ]
                .iter()
                .any(|needle| ku.contains(needle))
                    && !v.is_empty()
                {
                    *v = "***REDACTED***".to_owned();
                }
            }
        }

        let mut map = Map::new();
        for (k, v) in &pairs {
            map.insert(k.clone(), Value::String(v.clone()));
        }
        let structured_obj = Value::Object(map);

        let rendered = match to {
            "json" => serde_json::to_string_pretty(&structured_obj)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "yaml" => serde_yaml_ng::to_string(&structured_obj)
                .map_err(|e| ToolError::Execution(e.to_string()))?
                .trim_end()
                .to_owned(),
            "dotenv" => pairs
                .iter()
                .map(|(k, v)| {
                    if v.contains(char::is_whitespace)
                        || v.contains('#')
                        || v.contains('"')
                        || v.contains('\\')
                    {
                        let esc = v
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('\n', "\\n")
                            .replace('\r', "\\r")
                            .replace('\t', "\\t");
                        format!("{k}=\"{esc}\"")
                    } else {
                        format!("{k}={v}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "shell-export" => pairs
                .iter()
                .map(|(k, v)| {
                    let esc = v.replace('\'', "'\"'\"'");
                    format!("export {k}='{esc}'")
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "docker-args" => pairs
                .iter()
                .map(|(k, v)| {
                    let esc = v.replace('\'', "'\"'\"'");
                    format!("--env '{k}={esc}'")
                })
                .collect::<Vec<_>>()
                .join(" \\\n  "),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "to".to_owned(),
                    reason: format!("unsupported target `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(rendered, structured_obj))
    }
}

fn looks_like_yaml_env(trimmed: &str) -> bool {
    if trimmed.starts_with("---") {
        return true;
    }
    let first_non_comment = trimmed
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'));
    let Some(first) = first_non_comment else {
        return false;
    };
    let colon_pos = first.find(": ");
    let eq_pos = first.find('=');
    match (colon_pos, eq_pos) {
        (Some(c), Some(e)) => c < e,
        (Some(_), None) => true,
        _ => false,
    }
}

fn unescape_dotenv_double_quoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('$') => out.push('$'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_dotenv(raw: &str) -> ToolResult<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let stripped = trimmed
            .strip_prefix("export ")
            .unwrap_or(trimmed)
            .trim_start();
        let (k, raw_v) = stripped.split_once('=').ok_or_else(|| {
            ToolError::InvalidInput(format!(
                "line {}: expected `KEY=VALUE`, got `{trimmed}`",
                idx + 1
            ))
        })?;
        let key = k.trim().to_owned();
        if key.is_empty() {
            return Err(ToolError::InvalidInput(format!(
                "line {}: empty environment variable key",
                idx + 1
            )));
        }
        let v_trim = raw_v.trim();

        let val = if let Some(inner) = v_trim.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            unescape_dotenv_double_quoted(inner)
        } else if let Some(inner) = v_trim.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
            inner.to_owned()
        } else {
            v_trim
                .split_once(" #")
                .map(|(head, _)| head.trim_end())
                .unwrap_or(v_trim)
                .to_owned()
        };
        out.push((key, val));
    }
    Ok(out)
}

fn flatten_value_to_env(prefix: &str, val: &Value, out: &mut Vec<(String, String)>) {
    match val {
        Value::Object(map) => {
            for (k, child) in map {
                let seg = k
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() {
                            c.to_ascii_uppercase()
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>();
                let next = if prefix.is_empty() {
                    seg
                } else {
                    format!("{prefix}_{seg}")
                };
                flatten_value_to_env(&next, child, out);
            }
        }
        Value::String(s) => out.push((prefix.to_owned(), s.clone())),
        Value::Null => out.push((prefix.to_owned(), String::new())),
        other => out.push((prefix.to_owned(), other.to_string())),
    }
}
