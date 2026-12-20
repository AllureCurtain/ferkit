//! Structured Log Parser & Analytics (Nginx / Apache Combined, Logfmt, NDJSON) (`log-parse`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Auto-detects and parses Nginx/Apache Combined access logs, `key=value` Logfmt lines,
/// or NDJSON streams into structured JSON or aggregated traffic/error/latency analytics.
pub struct LogParseTool;

fn nginx_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"^(\S+)\s+\S+\s+(\S+)\s+\[([^\]]+)\]\s+"([A-Z]+)\s+([^\s"]+)\s*([^"]*)"\s+(\d{3})\s+(\d+|-)(?:\s+"([^"]*)"\s+"([^"]*)")?"#,
        )
        .expect("valid nginx combined log regex")
    })
}

impl Tool for LogParseTool {
    fn id(&self) -> &'static str {
        "log-parse"
    }

    fn name(&self) -> &'static str {
        "Access Log / Logfmt / NDJSON Parser"
    }

    fn summary(&self) -> &'static str {
        "Parse Nginx/Apache access logs, Logfmt (`k=v`), or NDJSON into structured JSON or latency/status stats"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["nginx-log", "logfmt", "ndjson-parse"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "log",
            "nginx",
            "apache",
            "access",
            "logfmt",
            "ndjson",
            "jsonl",
            "analytics",
            "status",
            "latency",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let first = sample.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        if nginx_regex().is_match(first.trim()) {
            return Confidence::new(0.93);
        }
        let logfmt_lines = sample
            .lines()
            .take(5)
            .filter(|l| {
                let pairs = l
                    .split_whitespace()
                    .filter(|tok| {
                        tok.split_once('=').is_some_and(|(k, v)| {
                            !k.is_empty()
                                && !v.is_empty()
                                && k.chars()
                                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                        })
                    })
                    .count();
                pairs >= 3
            })
            .count();
        if logfmt_lines >= 2 {
            return Confidence::new(0.84);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "format",
                "Log Format",
                "Auto-detect or force Nginx/Apache access log, Logfmt, or NDJSON parsing",
                vec!["auto", "nginx", "logfmt", "ndjson"],
                "auto",
            ),
            OptionSpec::select_opt(
                "output",
                "Output View",
                "Emit aggregated analytics summary or full parsed JSON array",
                vec!["summary", "json-rows"],
                "summary",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("203.0.113.5 - - [18/Dec/2026:10:12:01 +0000] \"GET /api/v1/tools HTTP/2.0\" 200 4120 \"-\" \"curl/8.6\"\n203.0.113.9 - - [18/Dec/2026:10:12:03 +0000] \"POST /api/v1/run HTTP/2.0\" 429 128 \"-\" \"FerKit/1.0\"\n203.0.113.5 - - [18/Dec/2026:10:12:05 +0000] \"GET /api/v1/health HTTP/2.0\" 502 64 \"-\" \"k8s-probe\""))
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

        let fmt = options.get_str("format", "auto");
        let output_view = options.get_str("output", "summary");

        let mut rows: Vec<Value> = Vec::new();
        let mut unparsed = 0usize;
        let mut detected_counts: BTreeMap<&'static str, usize> = BTreeMap::new();

        for (idx, line) in raw.lines().enumerate() {
            cancel.check()?;
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            let parsed = match fmt {
                "nginx" => parse_nginx_line(l).map(|v| ("nginx", v)),
                "logfmt" => parse_logfmt_line(l).map(|v| ("logfmt", v)),
                "ndjson" => serde_json::from_str::<Value>(l)
                    .ok()
                    .filter(Value::is_object)
                    .map(|v| ("ndjson", v)),
                "auto" => {
                    if l.starts_with('{') {
                        serde_json::from_str::<Value>(l)
                            .ok()
                            .filter(Value::is_object)
                            .map(|v| ("ndjson", v))
                    } else if let Some(v) = parse_nginx_line(l) {
                        Some(("nginx", v))
                    } else {
                        parse_logfmt_line(l).map(|v| ("logfmt", v))
                    }
                }
                other => {
                    return Err(ToolError::InvalidOption {
                        key: "mode".to_owned(),
                        reason: format!("unsupported format `{other}`"),
                    })
                }
            };

            if let Some((kind, mut val)) = parsed {
                *detected_counts.entry(kind).or_default() += 1;
                if let Some(obj) = val.as_object_mut() {
                    obj.entry("_line".to_owned())
                        .or_insert_with(|| json!(idx + 1));
                }
                rows.push(val);
            } else {
                unparsed += 1;
            }
        }

        if rows.is_empty() {
            return Err(ToolError::InvalidInput(
                "no log lines could be parsed as Nginx/Apache, Logfmt, or NDJSON".into(),
            ));
        }

        if output_view == "json-rows" {
            let val = Value::Array(rows);
            let text = serde_json::to_string_pretty(&val)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(text, val));
        }

        // Analytics summary
        let mut statuses: BTreeMap<String, usize> = BTreeMap::new();
        let mut levels: BTreeMap<String, usize> = BTreeMap::new();
        let mut paths: BTreeMap<String, usize> = BTreeMap::new();
        let mut ips: BTreeMap<String, usize> = BTreeMap::new();
        let mut latencies: Vec<f64> = Vec::new();
        let mut total_bytes = 0u64;

        for row in &rows {
            if let Some(st) = row.get("status") {
                let s = match st {
                    Value::Number(n) => n.to_string(),
                    Value::String(s) => s.clone(),
                    _ => String::new(),
                };
                if !s.is_empty() {
                    *statuses.entry(s).or_default() += 1;
                }
            }
            if let Some(lv) = row
                .get("level")
                .or_else(|| row.get("lvl"))
                .or_else(|| row.get("severity"))
                .and_then(Value::as_str)
            {
                *levels.entry(lv.to_ascii_uppercase()).or_default() += 1;
            }
            if let Some(p) = row
                .get("path")
                .or_else(|| row.get("url"))
                .or_else(|| row.get("uri"))
                .and_then(Value::as_str)
            {
                *paths.entry(p.to_owned()).or_default() += 1;
            }
            if let Some(ip) = row
                .get("ip")
                .or_else(|| row.get("remote_addr"))
                .or_else(|| row.get("client_ip"))
                .and_then(Value::as_str)
            {
                *ips.entry(ip.to_owned()).or_default() += 1;
            }
            if let Some(b) = row.get("bytes").and_then(Value::as_u64) {
                total_bytes += b;
            }
            for key in ["latency_ms", "duration_ms", "ms", "duration", "rt"] {
                if let Some(v) = row.get(key) {
                    if let Some(f) = parse_latency_ms(v) {
                        latencies.push(f);
                        break;
                    }
                }
            }
        }

        latencies.sort_by(|a, b| a.total_cmp(b));
        let latency_stats = if latencies.is_empty() {
            Value::Null
        } else {
            let p50 = percentile(&latencies, 0.50);
            let p95 = percentile(&latencies, 0.95);
            let p99 = percentile(&latencies, 0.99);
            let avg = latencies.iter().sum::<f64>() / latencies.len() as f64;
            json!({
                "samples": latencies.len(),
                "min_ms": latencies[0],
                "avg_ms": (avg * 100.0).round() / 100.0,
                "p50_ms": p50,
                "p95_ms": p95,
                "p99_ms": p99,
                "max_ms": *latencies.last().unwrap_or(&0.0),
            })
        };

        let top_paths = top_n_map(&paths, 10);
        let top_ips = top_n_map(&ips, 10);

        let summary = json!({
            "parsed_lines": rows.len(),
            "unparsed_lines": unparsed,
            "detected_formats": detected_counts,
            "status_codes": statuses,
            "log_levels": levels,
            "total_bytes": total_bytes,
            "latency_ms": latency_stats,
            "top_paths": top_paths,
            "top_ips": top_ips,
        });
        let text = serde_json::to_string_pretty(&summary)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(text, summary))
    }
}

fn parse_nginx_line(line: &str) -> Option<Value> {
    let caps = nginx_regex().captures(line)?;
    let status: u16 = caps.get(7)?.as_str().parse().ok()?;
    let bytes: u64 = caps
        .get(8)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    Some(json!({
        "ip": caps.get(1).map(|m| m.as_str()).unwrap_or(""),
        "user": caps.get(2).map(|m| m.as_str()).unwrap_or("-"),
        "timestamp": caps.get(3).map(|m| m.as_str()).unwrap_or(""),
        "method": caps.get(4).map(|m| m.as_str()).unwrap_or(""),
        "path": caps.get(5).map(|m| m.as_str()).unwrap_or(""),
        "protocol": caps.get(6).map(|m| m.as_str()).unwrap_or(""),
        "status": status,
        "bytes": bytes,
        "referer": caps.get(9).map(|m| m.as_str()).unwrap_or(""),
        "user_agent": caps.get(10).map(|m| m.as_str()).unwrap_or(""),
    }))
}

fn parse_logfmt_line(line: &str) -> Option<Value> {
    let mut map = Map::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let k_start = i;
        while i < chars.len() && chars[i] != '=' && !chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '=' {
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            continue;
        }
        let key: String = chars[k_start..i].iter().collect();
        i += 1; // skip '='
        let val = if i < chars.len() && chars[i] == '"' {
            i += 1;
            let mut s = String::new();
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    s.push(chars[i + 1]);
                    i += 2;
                } else if chars[i] == '"' {
                    i += 1;
                    break;
                } else {
                    s.push(chars[i]);
                    i += 1;
                }
            }
            Value::String(s)
        } else {
            let v_start = i;
            while i < chars.len() && !chars[i].is_whitespace() {
                i += 1;
            }
            let raw_v: String = chars[v_start..i].iter().collect();
            if let Ok(num) = raw_v.parse::<i64>() {
                Value::Number(num.into())
            } else if let Ok(f) = raw_v.parse::<f64>() {
                serde_json::Number::from_f64(f)
                    .map(Value::Number)
                    .unwrap_or(Value::String(raw_v))
            } else if raw_v == "true" {
                Value::Bool(true)
            } else if raw_v == "false" {
                Value::Bool(false)
            } else {
                Value::String(raw_v)
            }
        };
        if !key.is_empty() {
            map.insert(key, val);
        }
    }
    if map.len() >= 2 {
        Some(Value::Object(map))
    } else {
        None
    }
}

fn parse_latency_ms(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim();
            if let Some(ms) = t.strip_suffix("ms") {
                ms.trim().parse().ok()
            } else if let Some(us) = t.strip_suffix("us").or_else(|| t.strip_suffix("µs")) {
                us.trim().parse::<f64>().ok().map(|x| x / 1000.0)
            } else if let Some(sec) = t.strip_suffix('s') {
                sec.trim().parse::<f64>().ok().map(|x| x * 1000.0)
            } else {
                t.parse().ok()
            }
        }
        _ => None,
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn top_n_map(map: &BTreeMap<String, usize>, n: usize) -> Vec<Value> {
    let mut items: Vec<(&String, &usize)> = map.iter().collect();
    items.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    items
        .into_iter()
        .take(n)
        .map(|(k, v)| json!({"value": k, "count": v}))
        .collect()
}
