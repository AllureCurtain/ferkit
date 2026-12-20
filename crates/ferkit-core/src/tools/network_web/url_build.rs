//! Structured URL & Query Parameter Builder / Sorter (`url-build`).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Builds clean percent-encoded URLs from JSON or `key=value` lines + a base URL,
/// or canonically sorts/deduplicates query parameters of an existing URL.
pub struct UrlBuildTool;

impl Tool for UrlBuildTool {
    fn id(&self) -> &'static str {
        "url-build"
    }

    fn name(&self) -> &'static str {
        "URL & Query Parameter Builder"
    }

    fn summary(&self) -> &'static str {
        "Build percent-encoded URLs from JSON or key=value pairs, merge params, or sort query strings"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["build-url", "query-build"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["url", "query", "params", "build", "encode", "sort", "merge"]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "base_url",
                "Base URL",
                "Base URL to append or merge query parameters onto (optional if input JSON has `base_url`)",
                "https://api.ferkit.dev/v1/search",
            )
            .as_wide(),
            OptionSpec::bool_opt(
                "sort_keys",
                "Sort Query Keys",
                "Sort query parameters alphabetically for canonical cache keys",
                true,
            ),
            OptionSpec::bool_opt(
                "drop_empty",
                "Drop Empty Values",
                "Omit query parameters whose values are empty or null",
                false,
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "q=ferkit rust\nlang=zh-CN\npage=1\nempty=",
        ))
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
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let base_opt = options
            .get_str("base_url", "https://api.ferkit.dev/v1/search")
            .trim();
        let sort_keys = options.get_bool("sort_keys", true);
        let drop_empty = options.get_bool("drop_empty", false);

        // If input itself is a full URL, canonicalize / sort its query parameters
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            let mut parsed = Url::parse(trimmed)
                .map_err(|e| ToolError::InvalidInput(format!("invalid URL: {e}")))?;
            let pairs: Vec<(String, String)> = parsed
                .query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .filter(|(_, v)| !drop_empty || !v.is_empty())
                .collect();
            let mut final_pairs = pairs;
            if sort_keys {
                final_pairs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            }
            {
                let mut qp = parsed.query_pairs_mut();
                qp.clear();
                for (k, v) in &final_pairs {
                    qp.append_pair(k, v);
                }
            }
            if final_pairs.is_empty() {
                parsed.set_query(None);
            }
            let out: String = parsed.into();
            return Ok(ToolOutput::with_structured(
                out.clone(),
                json!({"url": out, "param_count": final_pairs.len()}),
            ));
        }

        // Parse input as JSON object or `key=value` lines
        let mut base_url_str = base_opt.to_owned();
        let mut fragment: Option<String> = None;
        let mut params: Vec<(String, String)> = Vec::new();

        if trimmed.starts_with('{') {
            let val: Value = serde_json::from_str(trimmed)
                .map_err(|e| ToolError::InvalidInput(format!("invalid JSON parameters: {e}")))?;
            let map = val
                .as_object()
                .ok_or_else(|| ToolError::InvalidInput("JSON input must be an object".into()))?;
            let source_map = if let Some(inner) = map.get("params").and_then(Value::as_object) {
                if let Some(b) = map.get("base_url").and_then(Value::as_str) {
                    base_url_str = b.to_owned();
                }
                if let Some(f) = map.get("fragment").and_then(Value::as_str) {
                    fragment = Some(f.to_owned());
                }
                inner
            } else {
                map
            };
            for (k, v) in source_map {
                match v {
                    Value::Null => {
                        if !drop_empty {
                            params.push((k.clone(), String::new()));
                        }
                    }
                    Value::Array(arr) => {
                        for item in arr {
                            let s = value_to_param_str(item);
                            if !drop_empty || !s.is_empty() {
                                params.push((k.clone(), s));
                            }
                        }
                    }
                    other => {
                        let s = value_to_param_str(other);
                        if !drop_empty || !s.is_empty() {
                            params.push((k.clone(), s));
                        }
                    }
                }
            }
        } else {
            for line in trimmed.lines() {
                let l = line.trim();
                if l.is_empty() || l.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = l.split_once('=').or_else(|| l.split_once(':')) {
                    let ks = k.trim().to_owned();
                    let vs = v.trim().to_owned();
                    if !drop_empty || !vs.is_empty() {
                        params.push((ks, vs));
                    }
                }
            }
        }

        let mut url = Url::parse(&base_url_str).map_err(|e| ToolError::InvalidOption {
            key: "base_url".to_owned(),
            reason: format!("invalid base_url `{base_url_str}`: {e}"),
        })?;

        // Merge existing base_url query params with new ones (new params override existing keys)
        let mut merged: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (k, v) in url.query_pairs() {
            merged
                .entry(k.into_owned())
                .or_default()
                .push(v.into_owned());
        }
        let mut overridden: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (k, _) in &params {
            if overridden.insert(k.clone()) {
                merged.remove(k);
            }
        }

        let mut ordered: Vec<(String, String)> = Vec::new();
        for (k, vs) in merged {
            for v in vs {
                ordered.push((k.clone(), v));
            }
        }
        ordered.extend(params);
        if sort_keys {
            ordered.sort_by(|a, b| a.0.cmp(&b.0));
        }

        {
            let mut qp = url.query_pairs_mut();
            qp.clear();
            for (k, v) in &ordered {
                qp.append_pair(k, v);
            }
        }
        if ordered.is_empty() {
            url.set_query(None);
        }
        if let Some(frag) = fragment {
            url.set_fragment(Some(frag.trim_start_matches('#')));
        }

        let built: String = url.into();
        Ok(ToolOutput::with_structured(
            built.clone(),
            json!({
                "url": built,
                "param_count": ordered.len(),
            }),
        ))
    }
}

fn value_to_param_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
