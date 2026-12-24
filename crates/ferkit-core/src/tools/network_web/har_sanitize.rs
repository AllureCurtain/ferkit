//! HTTP Archive (`.har`) capture analyzer & secret sanitizer (`har-sanitize`).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const SENSITIVE_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "x-auth-token",
    "x-csrf-token",
    "x-xsrf-token",
    "api-key",
    "apikey",
];

const SENSITIVE_PARAMS: &[&str] = &[
    "token",
    "access_token",
    "refresh_token",
    "id_token",
    "api_key",
    "apikey",
    "key",
    "secret",
    "password",
    "passwd",
    "sig",
    "signature",
    "code",
];

/// Analyzes HTTP Archive (`.har`) JSON exports (status breakdown, slowest calls, domains, transfer
/// size) or strips sensitive headers, cookies, tokens, and credentials before sharing.
pub struct HarSanitizeTool;

impl Tool for HarSanitizeTool {
    fn id(&self) -> &'static str {
        "har-sanitize"
    }

    fn name(&self) -> &'static str {
        "HAR Analyzer & Secret Sanitizer"
    }

    fn summary(&self) -> &'static str {
        "Summarize browser .har captures (latency, status codes, domains) or scrub auth headers & cookies"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["har", "har-scrub", "har-analyze"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "har", "http", "archive", "sanitize", "scrub", "redact", "cookies", "auth", "latency",
            "devtools",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.starts_with('{') && s.contains("\"log\"") && s.contains("\"entries\"") {
            return Confidence::new(0.95);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Scrub secrets from the HAR JSON or emit a performance & status summary",
                vec!["sanitize", "analyze"],
                "sanitize",
            ),
            OptionSpec::bool_opt(
                "strip_bodies",
                "Strip Response Bodies",
                "Also redact response content.text payloads in sanitize mode",
                false,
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
        Some(ToolSample::single("{\"log\":{\"version\":\"1.2\",\"entries\":[{\"time\":42,\"request\":{\"method\":\"POST\",\"url\":\"https://api.ferkit.dev/v1/auth?api_key=secret123\",\"headers\":[{\"name\":\"Authorization\",\"value\":\"Bearer eyJhbGciOiJIUzI1NiJ9.secret\"},{\"name\":\"Content-Type\",\"value\":\"application/json\"}],\"cookies\":[{\"name\":\"sid\",\"value\":\"abc999\"}]},\"response\":{\"status\":200,\"headers\":[{\"name\":\"Set-Cookie\",\"value\":\"sid=xyz\"}],\"content\":{\"size\":512,\"mimeType\":\"application/json\"}}}]}}"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        if raw.trim().is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }
        let mut doc: Value = serde_json::from_str(&raw)
            .map_err(|e| ToolError::InvalidInput(format!("invalid HAR JSON: {e}")))?;

        let mode = options.get_str("mode", "sanitize");
        let strip_bodies = options.get_bool("strip_bodies", false);

        if doc.get("log").and_then(|l| l.get("entries")).is_none() {
            return Err(ToolError::InvalidInput(
                "JSON does not look like a HAR file (expected `log.entries` array)".into(),
            ));
        }

        match mode {
            "analyze" => analyze_har(&doc, cancel),
            "sanitize" => sanitize_har(&mut doc, strip_bodies, cancel),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn is_sensitive_name(name: &str, list: &[&str]) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    list.iter()
        .any(|s| lower == *s || lower.contains("token") || lower.contains("secret"))
}

fn sanitize_url(raw_url: &str) -> (String, usize) {
    let Ok(mut parsed) = Url::parse(raw_url) else {
        return (raw_url.to_owned(), 0);
    };
    let mut redacted = 0usize;
    if parsed.password().is_some() {
        let _ = parsed.set_password(Some("REDACTED"));
        redacted += 1;
    }
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| {
            if is_sensitive_name(&k, SENSITIVE_PARAMS) {
                redacted += 1;
                (k.into_owned(), "[REDACTED]".to_owned())
            } else {
                (k.into_owned(), v.into_owned())
            }
        })
        .collect();
    if !pairs.is_empty() {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        for (k, v) in pairs {
            qp.append_pair(&k, &v);
        }
    }
    (parsed.into(), redacted)
}

fn sanitize_har(
    doc: &mut Value,
    strip_bodies: bool,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let mut headers_redacted = 0usize;
    let mut cookies_redacted = 0usize;
    let mut params_redacted = 0usize;
    let mut bodies_redacted = 0usize;

    if let Some(entries) = doc
        .get_mut("log")
        .and_then(|l| l.get_mut("entries"))
        .and_then(Value::as_array_mut)
    {
        for entry in entries {
            cancel.check()?;
            if let Some(req) = entry.get_mut("request") {
                if let Some(url_str) = req.get("url").and_then(Value::as_str) {
                    let (clean, count) = sanitize_url(url_str);
                    params_redacted += count;
                    req["url"] = Value::String(clean);
                }
                if let Some(hdrs) = req.get_mut("headers").and_then(Value::as_array_mut) {
                    for h in hdrs {
                        if let Some(name) = h.get("name").and_then(Value::as_str) {
                            if is_sensitive_name(name, SENSITIVE_HEADERS) {
                                h["value"] = Value::String("[REDACTED]".to_owned());
                                headers_redacted += 1;
                            }
                        }
                    }
                }
                if let Some(cookies) = req.get_mut("cookies").and_then(Value::as_array_mut) {
                    for c in cookies {
                        c["value"] = Value::String("[REDACTED]".to_owned());
                        cookies_redacted += 1;
                    }
                }
                if let Some(qs) = req.get_mut("queryString").and_then(Value::as_array_mut) {
                    for q in qs {
                        if let Some(name) = q.get("name").and_then(Value::as_str) {
                            if is_sensitive_name(name, SENSITIVE_PARAMS) {
                                q["value"] = Value::String("[REDACTED]".to_owned());
                                params_redacted += 1;
                            }
                        }
                    }
                }
            }
            if let Some(res) = entry.get_mut("response") {
                if let Some(hdrs) = res.get_mut("headers").and_then(Value::as_array_mut) {
                    for h in hdrs {
                        if let Some(name) = h.get("name").and_then(Value::as_str) {
                            if is_sensitive_name(name, SENSITIVE_HEADERS) {
                                h["value"] = Value::String("[REDACTED]".to_owned());
                                headers_redacted += 1;
                            }
                        }
                    }
                }
                if let Some(cookies) = res.get_mut("cookies").and_then(Value::as_array_mut) {
                    for c in cookies {
                        c["value"] = Value::String("[REDACTED]".to_owned());
                        cookies_redacted += 1;
                    }
                }
                if strip_bodies {
                    if let Some(content) = res.get_mut("content").and_then(Value::as_object_mut) {
                        if content.contains_key("text") {
                            content.insert(
                                "text".to_owned(),
                                Value::String("[REDACTED_BODY]".to_owned()),
                            );
                            bodies_redacted += 1;
                        }
                    }
                }
            }
        }
    }

    let text =
        serde_json::to_string_pretty(doc).map_err(|e| ToolError::Execution(e.to_string()))?;
    let structured = json!({
        "headers_redacted": headers_redacted,
        "cookies_redacted": cookies_redacted,
        "params_redacted": params_redacted,
        "bodies_redacted": bodies_redacted,
        "har": doc,
    });
    Ok(ToolOutput::with_structured(text, structured))
}

fn analyze_har(doc: &Value, cancel: &CancellationToken) -> ToolResult<ToolOutput> {
    let entries = doc
        .get("log")
        .and_then(|l| l.get("entries"))
        .and_then(Value::as_array)
        .ok_or_else(|| ToolError::InvalidInput("missing `log.entries` array".into()))?;

    let mut status_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut host_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_bytes = 0u64;
    let mut total_time_ms = 0.0f64;
    let mut slowest: Vec<(f64, String, u64, String)> = Vec::new();

    for entry in entries {
        cancel.check()?;
        let method = entry
            .pointer("/request/method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .to_owned();
        let url_str = entry
            .pointer("/request/url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let status = entry
            .pointer("/response/status")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let time_ms = entry.get("time").and_then(Value::as_f64).unwrap_or(0.0);
        let size = entry
            .pointer("/response/bodySize")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0) as u64;

        total_bytes += size;
        total_time_ms += time_ms;
        *status_counts.entry(status.to_string()).or_default() += 1;

        let host = Url::parse(&url_str)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "(unknown)".to_owned());
        *host_counts.entry(host).or_default() += 1;

        slowest.push((time_ms, method, status, url_str));
    }

    slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
    let top_slowest: Vec<_> = slowest
        .into_iter()
        .take(10)
        .map(|(ms, m, s, u)| json!({"time_ms": (ms * 100.0).round() / 100.0, "method": m, "status": s, "url": u}))
        .collect();

    let summary = json!({
        "entry_count": entries.len(),
        "total_response_bytes": total_bytes,
        "total_time_ms": (total_time_ms * 100.0).round() / 100.0,
        "status_counts": status_counts,
        "host_counts": host_counts,
        "slowest_requests": top_slowest,
    });
    let text =
        serde_json::to_string_pretty(&summary).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, summary))
}
