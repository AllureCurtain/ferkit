//! URL & Query Parameter Inspector (`url-parse`).

use serde_json::{json, Map, Value};
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::ToolOptions;
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Breaks down a URL into structured components and decoded query parameters.
pub struct UrlParseTool;

impl Tool for UrlParseTool {
    fn id(&self) -> &'static str {
        "url-parse"
    }

    fn name(&self) -> &'static str {
        "URL & Query Inspector"
    }

    fn summary(&self) -> &'static str {
        "Decompose URLs into scheme, host, port, path segments, fragment, and decoded query parameters"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["url", "uri", "query", "params", "host", "parse"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if !s.contains(char::is_whitespace)
            && (s.starts_with("https://") || s.starts_with("http://"))
            && Url::parse(s).is_ok()
        {
            Confidence::new(0.84)
        } else {
            Confidence::NONE
        }
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "https://api.ferkit.dev:8443/v1/tools?q=rust+gpui&mode=offline#top",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        _options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        let parsed = Url::parse(trimmed)
            .map_err(|e| ToolError::InvalidInput(format!("invalid URL `{trimmed}`: {e}")))?;

        let mut query_map = Map::new();
        let mut query_pairs = Vec::new();
        for (k, v) in parsed.query_pairs() {
            query_pairs.push(json!({ "key": k, "value": v }));
            match query_map.get_mut(k.as_ref()) {
                None => {
                    query_map.insert(k.into_owned(), Value::String(v.into_owned()));
                }
                Some(Value::Array(arr)) => {
                    arr.push(Value::String(v.into_owned()));
                }
                Some(existing) => {
                    let prev = existing.take();
                    *existing = Value::Array(vec![prev, Value::String(v.into_owned())]);
                }
            }
        }

        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|it| it.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();

        let structured = json!({
            "href": parsed.as_str(),
            "origin": parsed.origin().ascii_serialization(),
            "scheme": parsed.scheme(),
            "username": (!parsed.username().is_empty()).then(|| parsed.username()),
            "host": parsed.host_str(),
            "port": parsed.port_or_known_default(),
            "explicit_port": parsed.port(),
            "path": parsed.path(),
            "path_segments": segments,
            "query": query_map,
            "query_pairs": query_pairs,
            "fragment": parsed.fragment(),
        });

        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}
