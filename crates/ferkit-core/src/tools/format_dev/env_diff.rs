//! `.env` Environment Configuration Comparator (`env-diff`, two-pane).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Compares two `.env` files (e.g. `.env.example` vs `.env.production`) and highlights missing
/// keys, extra keys, empty values, and changed values (with secret masking by default).
pub struct EnvDiffTool;

impl Tool for EnvDiffTool {
    fn id(&self) -> &'static str {
        "env-diff"
    }

    fn name(&self) -> &'static str {
        ".env Config Comparator"
    }

    fn summary(&self) -> &'static str {
        "Compare two .env files to spot missing, extra, empty, or changed variables with optional secret masking"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::FormatDev
    }

    fn is_two_pane(&self) -> bool {
        true
    }

    fn two_pane_labels(&self) -> (&'static str, &'static str, &'static str) {
        (
            "Base .env (Left)",
            "Target .env (Right)",
            ".env Diff Report",
        )
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["dotenv-diff", "compare-env"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "env", "dotenv", "diff", "config", "compare", "secrets", "devops",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "output",
                "Output Mode",
                "Show audit report, structured JSON diff, or a merged .env template",
                vec!["report", "merged-template", "json"],
                "report",
            ),
            OptionSpec::bool_opt(
                "mask_secrets",
                "Mask Sensitive Values",
                "Mask values of keys containing SECRET, TOKEN, PASSWORD, or KEY",
                true,
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("bash"), None)
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::pair("APP_ENV=staging\nHTTP_PORT=8080\nLOG_LEVEL=debug\nAPI_SECRET=stg_secret_001\nLEGACY_FLAG=true", "APP_ENV=production\nHTTP_PORT=8080\nLOG_LEVEL=info\nAPI_SECRET=prod_secret_999\nREDIS_URL=redis://cache:6379"))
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
                "provide left .env (base/example) and right .env (target/prod), or separate with `\\n===\\n`"
                    .into(),
            )
        })?;
        let mask_secrets = options.get_bool("mask_secrets", true);
        let output = options.get_str("output", "report");

        let left = parse_dotenv(&left_raw);
        let right = parse_dotenv(&right_raw);

        let all_keys: BTreeSet<&String> = left.keys().chain(right.keys()).collect();
        let mut missing_in_right = Vec::new();
        let mut extra_in_right = Vec::new();
        let mut changed = Vec::new();
        let mut unchanged = Vec::new();
        let mut empty_in_right = Vec::new();

        for key in &all_keys {
            match (left.get(*key), right.get(*key)) {
                (Some(lv), None) => {
                    missing_in_right.push(json!({
                        "key": key,
                        "left": display_val(key, lv, mask_secrets),
                    }));
                }
                (None, Some(rv)) => {
                    extra_in_right.push(json!({
                        "key": key,
                        "right": display_val(key, rv, mask_secrets),
                    }));
                }
                (Some(lv), Some(rv)) => {
                    if rv.trim().is_empty() {
                        empty_in_right.push((*key).clone());
                    }
                    if lv != rv {
                        changed.push(json!({
                            "key": key,
                            "left": display_val(key, lv, mask_secrets),
                            "right": display_val(key, rv, mask_secrets),
                        }));
                    } else {
                        unchanged.push((*key).clone());
                    }
                }
                (None, None) => {}
            }
        }

        let structured = json!({
            "left_count": left.len(),
            "right_count": right.len(),
            "missing_in_right": missing_in_right,
            "extra_in_right": extra_in_right,
            "changed": changed,
            "empty_in_right": empty_in_right,
            "unchanged_count": unchanged.len(),
        });

        match output {
            "json" => {
                let text = serde_json::to_string_pretty(&structured)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, structured))
            }
            "merged-template" => {
                let mut lines = vec!["# Merged .env (Right overrides Left)".to_owned()];
                for key in &all_keys {
                    let val = right
                        .get(*key)
                        .or_else(|| left.get(*key))
                        .map(String::as_str)
                        .unwrap_or("");
                    let shown = display_val(key, val, mask_secrets);
                    lines.push(format!("{key}={shown}"));
                }
                Ok(ToolOutput::with_structured(lines.join("\n"), structured))
            }
            "report" => {
                let mut lines = vec![format!(
                    "Left: {} keys | Right: {} keys | Missing: {} | Extra: {} | Changed: {} | Unchanged: {}",
                    left.len(),
                    right.len(),
                    missing_in_right.len(),
                    extra_in_right.len(),
                    changed.len(),
                    unchanged.len(),
                )];
                lines.push("-".repeat(72));
                if !missing_in_right.is_empty() {
                    lines.push("\n[MISSING IN RIGHT]".to_owned());
                    for item in &missing_in_right {
                        lines.push(format!(
                            "  - {} (left={})",
                            item["key"].as_str().unwrap_or(""),
                            item["left"].as_str().unwrap_or("")
                        ));
                    }
                }
                if !extra_in_right.is_empty() {
                    lines.push("\n[EXTRA IN RIGHT]".to_owned());
                    for item in &extra_in_right {
                        lines.push(format!(
                            "  + {} (right={})",
                            item["key"].as_str().unwrap_or(""),
                            item["right"].as_str().unwrap_or("")
                        ));
                    }
                }
                if !changed.is_empty() {
                    lines.push("\n[CHANGED VALUES]".to_owned());
                    for item in &changed {
                        lines.push(format!(
                            "  ~ {}: {} -> {}",
                            item["key"].as_str().unwrap_or(""),
                            item["left"].as_str().unwrap_or(""),
                            item["right"].as_str().unwrap_or("")
                        ));
                    }
                }
                if !empty_in_right.is_empty() {
                    lines.push(format!(
                        "\n[EMPTY VALUES IN RIGHT]: {}",
                        empty_in_right.join(", ")
                    ));
                }
                if missing_in_right.is_empty() && extra_in_right.is_empty() && changed.is_empty() {
                    lines.push("\nBoth .env files are completely identical.".to_owned());
                }
                Ok(ToolOutput::with_structured(lines.join("\n"), structured))
            }
            other => Err(ToolError::InvalidOption {
                key: "output".to_owned(),
                reason: format!("unsupported output mode `{other}`"),
            }),
        }
    }
}

fn parse_dotenv(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let mut t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(rest) = t.strip_prefix("export ") {
            t = rest.trim();
        }
        if let Some((k, v)) = t.split_once('=') {
            let key = k.trim().to_owned();
            if key.is_empty() {
                continue;
            }
            let mut val = v.trim();
            if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
                || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
            {
                val = &val[1..val.len() - 1];
            } else if let Some(idx) = val.find(" #") {
                val = val[..idx].trim();
            }
            map.insert(key, val.to_owned());
        }
    }
    map
}

fn is_sensitive_key(key: &str) -> bool {
    let up = key.to_ascii_uppercase();
    [
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "API_KEY",
        "APIKEY",
        "PRIVATE",
        "CREDENTIAL",
        "AUTH",
        "SIGNING",
        "DATABASE_URL",
        "DSN",
    ]
    .iter()
    .any(|kw| up.contains(kw))
}

fn display_val(key: &str, val: &str, mask: bool) -> String {
    if !mask || val.is_empty() || !is_sensitive_key(key) {
        return val.to_owned();
    }
    let chars: Vec<char> = val.chars().collect();
    if chars.len() <= 6 {
        "******".to_owned()
    } else {
        let head: String = chars[..3].iter().collect();
        let tail: String = chars[chars.len() - 2..].iter().collect();
        format!("{head}***{tail}")
    }
}
