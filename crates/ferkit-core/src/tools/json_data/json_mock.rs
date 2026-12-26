//! Reproducible offline mock data generator driven by JSON Schema.

use super::json_schema_validate::offline_validator;
use crate::{
    CancellationToken, OptionSpec, Tool, ToolCategory, ToolError, ToolInput, ToolOptions,
    ToolOutput, ToolResult, ToolSample,
};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use regex_syntax::hir::{Class, Hir, HirKind};
use serde_json::{json, Map, Value};

/// Tool for generating deterministic, schema-validated JSON or JSONL fixtures.
pub struct JsonMockTool;

impl Tool for JsonMockTool {
    fn id(&self) -> &'static str {
        "json-mock"
    }
    fn name(&self) -> &'static str {
        "JSON Schema Data Generator"
    }
    fn summary(&self) -> &'static str {
        "Generate reproducible JSON or JSONL and validate each record offline"
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::JsonData
    }
    fn keywords(&self) -> &'static [&'static str] {
        &["fake", "schema", "mock", "seed", "random", "fixtures"]
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::int_opt(
                "seed",
                "Random Seed",
                "Seed for deterministic generation",
                42,
                Some(0),
                Some(2147483647),
            ),
            OptionSpec::int_opt(
                "count",
                "Count",
                "Records to generate",
                1,
                Some(1),
                Some(10000),
            ),
            OptionSpec::int_opt(
                "max_depth",
                "Depth Limit",
                "Maximum schema recursion",
                16,
                Some(1),
                Some(48),
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "JSON array or one record per line",
                vec!["array", "jsonl"],
                "array",
            ),
        ]
    }
    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            r#"{"type":"object","properties":{"id":{"type":"integer","minimum":1},"email":{"type":"string","format":"email"}},"required":["id","email"]}"#,
        ))
    }
    fn syntax_languages(&self, _: &ToolOptions) -> (Option<&'static str>, Option<&'static str>) {
        (Some("json"), Some("json"))
    }
    fn output_extension(&self, o: &ToolOptions) -> &'static str {
        if o.get_str("output", "") == "jsonl" {
            "jsonl"
        } else {
            "json"
        }
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let schema: Value = serde_json::from_str(&input.try_borrow_text()?).map_err(invalid)?;
        let validator = offline_validator(&schema, true)?;
        let seed = options.get_i64("seed", 42) as u64;
        let count = options.get_i64("count", 1).clamp(1, 10000);
        let mut generator = Generator {
            root: &schema,
            rng: StdRng::seed_from_u64(seed),
            cancel,
            depth: options.get_i64("max_depth", 16).clamp(1, 48) as usize,
            budget: 250000,
        };
        let lines = options.get_str("output", "array") == "jsonl";
        let mut out = if lines {
            String::new()
        } else {
            String::from("[")
        };
        for i in 0..count {
            let mut error = String::new();
            for _ in 0..64 {
                let candidate = generator.make(&schema, 0)?;
                if let Err(err) = validator.validate(&candidate) {
                    error = format!("{} at {}", err.kind().keyword(), err.instance_path());
                    continue;
                }
                if i > 0 {
                    out.push(if lines { '\n' } else { ',' });
                }
                out.push_str(&candidate.to_string());
                if out.len() > 16 * 1024 * 1024 {
                    return Err(invalid("Generated output exceeds 16 MiB"));
                }
                error.clear();
                break;
            }
            if !error.is_empty() {
                return Err(invalid(format!(
                    "Record {} failed validation after 64 attempts: {error}",
                    i + 1
                )));
            }
        }
        if !lines {
            out.push(']');
        }
        let mut summary = json!({"seed":seed,"count":count,"validated":true});
        if out.len() < 512 * 1024 {
            summary["records"] = if lines {
                Value::Array(
                    out.lines()
                        .map(serde_json::from_str)
                        .collect::<Result<_, _>>()
                        .map_err(invalid)?,
                )
            } else {
                serde_json::from_str(&out).map_err(invalid)?
            };
        }
        Ok(ToolOutput::with_structured(out, summary))
    }
}

fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
struct Generator<'a> {
    root: &'a Value,
    rng: StdRng,
    cancel: &'a CancellationToken,
    depth: usize,
    budget: usize,
}
impl Generator<'_> {
    fn make(&mut self, s: &Value, depth: usize) -> ToolResult<Value> {
        self.cancel.check()?;
        if depth > self.depth {
            return Err(invalid("Schema recursion exceeds max_depth"));
        }
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or_else(|| invalid("Generation budget exceeded"))?;
        if let Some(reference) = s["$ref"].as_str() {
            let target = reference
                .strip_prefix('#')
                .and_then(|p| self.root.pointer(p))
                .ok_or_else(|| invalid(format!("Unresolved local reference {reference}")))?;
            return self.make(target, depth + 1);
        }
        if let Some(v) = s.get("const") {
            return Ok(v.clone());
        }
        if let Some(values) = s["enum"].as_array().filter(|v| !v.is_empty()) {
            return Ok(values[self.rng.random_range(0..values.len())].clone());
        }
        for key in ["allOf", "anyOf", "oneOf"] {
            if let Some(parts) = s[key].as_array().filter(|v| !v.is_empty()) {
                let mut combined = s.clone();
                if let Some(obj) = combined.as_object_mut() {
                    obj.remove(key);
                }
                let parts = if key == "allOf" {
                    parts.as_slice()
                } else {
                    std::slice::from_ref(&parts[self.rng.random_range(0..parts.len())])
                };
                for part in parts {
                    merge_constraints(&mut combined, part);
                }
                return self.make(&combined, depth + 1);
            }
        }
        let kind = if let Some(kinds) = s["type"].as_array().filter(|a| !a.is_empty()) {
            kinds[self.rng.random_range(0..kinds.len())].as_str()
        } else {
            s["type"].as_str()
        };
        let kind = kind.unwrap_or_else(|| {
            if s.get("properties").is_some() || s.get("required").is_some() {
                "object"
            } else if s.get("items").is_some() {
                "array"
            } else if s.get("minimum").is_some() || s.get("maximum").is_some() {
                "number"
            } else if s["not"]["type"] == "string" {
                "integer"
            } else {
                "string"
            }
        });
        match kind {
            "object" => {
                let mut obj = Map::new();
                let required = s["required"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                if let Some(props) = s["properties"].as_object() {
                    for (k, sub) in props {
                        let needed = required.iter().any(|v| v.as_str() == Some(k));
                        if !needed
                            && (depth >= self.depth
                                || sub.get("$ref").is_some()
                                || self.rng.random_bool(0.25))
                        {
                            continue;
                        }
                        obj.insert(k.clone(), self.make(sub, depth + 1)?);
                    }
                }
                for key in required.iter().filter_map(Value::as_str) {
                    if !obj.contains_key(key) {
                        obj.insert(
                            key.into(),
                            self.make(&s["additionalProperties"], depth + 1)?,
                        );
                    }
                }
                Ok(Value::Object(obj))
            }
            "array" => {
                let count = self.size(s, "minItems", "maxItems", 3, 10000)?;
                let mut items = Vec::new();
                let mut unique = std::collections::HashSet::new();
                for _ in 0..count {
                    let mut v = self.make(&s["items"], depth + 1)?;
                    if s["uniqueItems"] == true {
                        let mut retries = 0;
                        while !unique.insert(v.to_string()) {
                            if retries >= 64 {
                                return Err(invalid("Cannot satisfy uniqueItems after 64 retries"));
                            }
                            v = self.make(&s["items"], depth + 1)?;
                            retries += 1;
                        }
                    }
                    items.push(v);
                }
                Ok(Value::Array(items))
            }
            "number" | "integer" => {
                let step =
                    s["multipleOf"]
                        .as_f64()
                        .unwrap_or(if kind == "integer" { 1. } else { 0.01 });
                let max = s["maximum"]
                    .as_f64()
                    .or_else(|| s["exclusiveMaximum"].as_f64());
                let min = s["minimum"]
                    .as_f64()
                    .or_else(|| s["exclusiveMinimum"].as_f64())
                    .unwrap_or_else(|| max.unwrap_or(0.).min(0.) - 100.);
                let lo = (min / step - 1e-10).ceil() as i64;
                let hi = (max.unwrap_or(min + 200.) / step + 1e-10).floor() as i64;
                if lo > hi {
                    return Err(invalid("No multiple within numeric bounds"));
                }
                let n = self.rng.random_range(lo..=hi) as f64 * step;
                if n.fract() == 0. {
                    Ok(json!(n as i64))
                } else {
                    Ok(json!(n))
                }
            }
            "boolean" => Ok(json!(self.rng.random_bool(0.5))),
            "null" => Ok(Value::Null),
            _ => {
                let id = self.rng.random_range(1..1000000);
                let string = match s["format"].as_str().unwrap_or("") {
                    "email" => format!("user{id}@example.org"),
                    "uuid" => uuid::Builder::from_random_bytes(self.rng.random())
                        .into_uuid()
                        .to_string(),
                    "date" => format!("2026-12-{:02}", 1 + id % 28),
                    "date-time" => "2026-12-23T12:34:56Z".into(),
                    "time" => "12:34:56Z".into(),
                    "uri" | "url" => format!("https://example.org/{id}"),
                    "ipv4" => format!("192.0.2.{}", id % 255),
                    _ => {
                        if let Some(pattern) = s["pattern"].as_str() {
                            let hir = regex_syntax::ParserBuilder::new()
                                .nest_limit(48)
                                .build()
                                .parse(pattern)
                                .map_err(invalid)?;
                            let mut text = String::new();
                            self.pattern(&hir, &mut text)?;
                            text
                        } else {
                            let n = self.size(s, "minLength", "maxLength", 12, 65536)?;
                            (0..n)
                                .map(|_| self.rng.random_range(b'a'..=b'z') as char)
                                .collect()
                        }
                    }
                };
                Ok(Value::String(string))
            }
        }
    }
    fn size(&mut self, s: &Value, min: &str, max: &str, usual: u64, cap: u64) -> ToolResult<usize> {
        let lo = s[min].as_u64().unwrap_or(0);
        let hi = s[max]
            .as_u64()
            .unwrap_or(usual.max(lo))
            .min(usual.max(lo))
            .min(cap);
        if lo > hi {
            return Err(invalid(format!(
                "Conflicting {min}/{max} or limit exceeded"
            )));
        }
        Ok(self.rng.random_range(lo..=hi) as usize)
    }
    fn pattern(&mut self, hir: &Hir, out: &mut String) -> ToolResult<()> {
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or_else(|| invalid("Pattern generation budget exceeded"))?;
        if out.len() > 65536 {
            return Err(invalid("Pattern exceeds 64 KiB"));
        }
        match hir.kind() {
            HirKind::Empty | HirKind::Look(_) => {}
            HirKind::Literal(l) => out.push_str(std::str::from_utf8(&l.0).map_err(invalid)?),
            HirKind::Class(Class::Unicode(c)) if !c.ranges().is_empty() => {
                let r = &c.ranges()[self.rng.random_range(0..c.ranges().len())];
                out.push(self.rng.random_range(r.start()..=r.end()));
            }
            HirKind::Capture(c) => self.pattern(&c.sub, out)?,
            HirKind::Concat(parts) => {
                for p in parts {
                    self.pattern(p, out)?;
                }
            }
            HirKind::Alternation(parts) => {
                let i = self.rng.random_range(0..parts.len());
                self.pattern(&parts[i], out)?;
            }
            HirKind::Repetition(r) => {
                let hi = r.max.unwrap_or(12.max(r.min)).min(r.min.saturating_add(32));
                for _ in 0..self.rng.random_range(r.min..=hi) {
                    self.pattern(&r.sub, out)?;
                }
            }
            _ => return Err(invalid("Unsupported regex character class")),
        }
        Ok(())
    }
}

fn merge_constraints(target: &mut Value, source: &Value) {
    if let Some(map) = source.as_object() {
        for (k, v) in map {
            if k == "properties" && target[k].is_object() {
                merge_constraints(&mut target[k], v);
                continue;
            }
            if k == "required" && target[k].is_array() {
                if let (Some(a), Some(b)) = (target[k].as_array_mut(), v.as_array()) {
                    a.extend_from_slice(b);
                }
                continue;
            }
            if let (Some(a), Some(b)) = (target[k].as_f64(), v.as_f64()) {
                if (k.starts_with("min") && a > b) || (k.starts_with("max") && a < b) {
                    continue;
                }
            }
            target[k] = v.clone();
        }
    }
}
