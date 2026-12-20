//! Structured Log & Text Entity Extractor (`text-extract`):
//! Extracts IPv4, IPv6, URLs, emails, domains, crypto hashes, JWTs, MACs, UUIDs, and ISO dates.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Extracts structured entities (IPs, URLs, emails, domains, hashes, JWTs, MACs, UUIDs, dates)
/// from arbitrary logs, config dumps, or incident reports.
pub struct TextExtractTool;

impl Tool for TextExtractTool {
    fn id(&self) -> &'static str {
        "text-extract"
    }

    fn name(&self) -> &'static str {
        "Log & IOC Entity Extractor"
    }

    fn summary(&self) -> &'static str {
        "Extract IPv4, IPv6, URLs, emails, domains, hashes, JWTs, MACs, UUIDs, or dates from arbitrary text"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TextDiff
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["extract", "ioc-extract", "grep-ioc", "extract-ips"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "extract", "ioc", "ip", "ipv4", "ipv6", "url", "email", "domain", "hash", "jwt", "mac",
            "uuid", "log",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "target",
                "Entity Type",
                "Which entity class to extract (`all` extracts every category)",
                vec![
                    "all", "ipv4", "ipv6", "url", "email", "domain", "hash", "jwt", "mac", "uuid",
                    "date",
                ],
                "all",
            ),
            OptionSpec::bool_opt("dedupe", "Deduplicate", "Return unique values only", true),
            OptionSpec::bool_opt(
                "sort",
                "Sort",
                "Sort extracted matches alphabetically",
                false,
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "Plain list, frequency counts, or JSON object",
                vec!["list", "counts", "json"],
                "list",
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("Alert from 198.51.100.24 -> https://api.ferkit.dev/v1/health contact ops@ferkit.dev sha256=e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let text = input.try_to_text()?;
        let target = options.get_str("target", "all");
        let dedupe = options.get_bool("dedupe", true);
        let sort = options.get_bool("sort", false);
        let output = options.get_str("output", "list");

        let kinds: Vec<&'static str> = if target == "all" {
            vec![
                "url", "email", "ipv4", "ipv6", "mac", "uuid", "jwt", "hash", "date", "domain",
            ]
        } else {
            let static_kind = match target {
                "ipv4" => "ipv4",
                "ipv6" => "ipv6",
                "url" => "url",
                "email" => "email",
                "domain" => "domain",
                "hash" => "hash",
                "jwt" => "jwt",
                "mac" => "mac",
                "uuid" => "uuid",
                "date" => "date",
                other => {
                    return Err(ToolError::InvalidOption {
                        key: "target".to_owned(),
                        reason: format!("unsupported entity target `{other}`"),
                    });
                }
            };
            vec![static_kind]
        };

        let mut results_map: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
        let mut counts_map: BTreeMap<&'static str, BTreeMap<String, usize>> = BTreeMap::new();
        let mut total = 0usize;

        for kind in kinds {
            cancel.check()?;
            let raw_matches = extract_kind(kind, &text);
            let mut freq: BTreeMap<String, usize> = BTreeMap::new();
            for m in &raw_matches {
                *freq.entry(m.clone()).or_insert(0) += 1;
            }
            let mut items = if dedupe {
                let mut seen = std::collections::HashSet::new();
                raw_matches
                    .into_iter()
                    .filter(|m| seen.insert(m.clone()))
                    .collect()
            } else {
                raw_matches
            };
            if sort {
                items.sort();
            }
            total += items.len();
            results_map.insert(kind, items);
            counts_map.insert(kind, freq);
        }

        let structured = json!({
            "target": target,
            "total": total,
            "matches": results_map,
            "counts": counts_map,
        });

        let rendered = match output {
            "json" => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "counts" => format_counts(&counts_map, target == "all"),
            "list" => format_list(&results_map, target == "all"),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "output".to_owned(),
                    reason: format!("unsupported output `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(rendered, structured))
    }
}

fn format_list(map: &BTreeMap<&'static str, Vec<String>>, multi: bool) -> String {
    if !multi {
        return map
            .values()
            .next()
            .map(|v| v.join("\n"))
            .unwrap_or_default();
    }
    let mut lines = Vec::new();
    for (kind, items) in map {
        if items.is_empty() {
            continue;
        }
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("=== {} ({}) ===", kind.to_uppercase(), items.len()));
        lines.extend(items.iter().cloned());
    }
    if lines.is_empty() {
        "(no matching entities found)".to_owned()
    } else {
        lines.join("\n")
    }
}

fn format_counts(map: &BTreeMap<&'static str, BTreeMap<String, usize>>, multi: bool) -> String {
    let mut lines = Vec::new();
    for (kind, freq) in map {
        if freq.is_empty() {
            continue;
        }
        if multi {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.push(format!("=== {} ===", kind.to_uppercase()));
        }
        let mut pairs: Vec<(&String, &usize)> = freq.iter().collect();
        pairs.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        for (val, count) in pairs {
            lines.push(format!("{count:>4}  {val}"));
        }
    }
    if lines.is_empty() {
        "(no matching entities found)".to_owned()
    } else {
        lines.join("\n")
    }
}

fn extract_kind(kind: &str, text: &str) -> Vec<String> {
    let re = pattern_for(kind);
    let mut out = Vec::new();
    for mat in re.find_iter(text) {
        let mut s = mat
            .as_str()
            .trim_end_matches([',', '.', ';', ')', ']', '>']);
        if kind == "ipv4" && s.parse::<std::net::Ipv4Addr>().is_err() {
            continue;
        }
        if kind == "ipv6" && s.parse::<std::net::Ipv6Addr>().is_err() {
            continue;
        }
        if kind == "domain" {
            // Skip pure IPv4 matches and file extensions that aren't domains
            if s.parse::<std::net::Ipv4Addr>().is_ok() {
                continue;
            }
            if let Some(tld) = s.rsplit('.').next() {
                if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
                    continue;
                }
            }
        }
        if kind == "url" {
            s = s.trim_end_matches(['"', '\'']);
        }
        out.push(s.to_owned());
    }
    out
}

fn pattern_for(kind: &str) -> &'static Regex {
    match kind {
        "ipv4" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").expect("valid ipv4 regex"))
        }
        "ipv6" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\b(?:[0-9a-fA-F]{1,4}:){2,7}[0-9a-fA-F]{0,4}\b|::1\b")
                    .expect("valid ipv6 regex")
            })
        }
        "url" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new(r#"https?://[^\s<>'"()\[\]]+"#).expect("valid url regex"))
        }
        "email" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b")
                    .expect("valid email regex")
            })
        }
        "domain" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(
                    r"\b(?:[a-zA-Z0-9](?:[a-zA-Z0-9\-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,24}\b",
                )
                .expect("valid domain regex")
            })
        }
        "hash" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\b(?:[0-9a-fA-F]{64}|[0-9a-fA-F]{40}|[0-9a-fA-F]{32})\b")
                    .expect("valid hash regex")
            })
        }
        "jwt" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\beyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]*\b")
                    .expect("valid jwt regex")
            })
        }
        "mac" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\b(?:[0-9a-fA-F]{2}[:-]){5}[0-9a-fA-F]{2}\b").expect("valid mac regex")
            })
        }
        "uuid" => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(
                    r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b",
                )
                .expect("valid uuid regex")
            })
        }
        _ => {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| {
                Regex::new(r"\b\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?)?\b")
                    .expect("valid date regex")
            })
        }
    }
}
