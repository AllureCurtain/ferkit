//! SOC URL/IOC Defang, Fang, Microsoft SafeLinks Unwrapper, and Tracker Stripper (`url-defang`).

use serde_json::json;
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const TRACKING_PARAMS: &[&str] = &[
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "utm_id",
    "utm_cid",
    "fbclid",
    "gclid",
    "gbraid",
    "wbraid",
    "dclid",
    "msclkid",
    "yclid",
    "mc_cid",
    "mc_eid",
    "_ga",
    "_gl",
    "_hsenc",
    "_hsmi",
    "igshid",
    "igsh",
    "si",
    "spm",
    "ref_src",
    "ref_url",
    "twclid",
    "ttclid",
    "li_fat_id",
];

/// Defangs/fangs IOC URLs & IPs for safe incident reports, unwraps Microsoft SafeLinks,
/// or strips marketing/UTM tracking parameters from URLs.
pub struct UrlDefangTool;

impl Tool for UrlDefangTool {
    fn id(&self) -> &'static str {
        "url-defang"
    }

    fn name(&self) -> &'static str {
        "URL Defang / Fang / Clean"
    }

    fn summary(&self) -> &'static str {
        "Defang or fang IOC URLs/IPs/emails, unwrap Microsoft SafeLinks, or strip UTM/tracking query params"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["defang", "fang", "safelinks", "clean-url", "strip-utm"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "defang",
            "fang",
            "ioc",
            "soc",
            "hxxp",
            "safelinks",
            "utm",
            "tracker",
            "url",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Defang IOCs, restore (fang) defanged IOCs, unwrap SafeLinks, or strip tracking parameters",
            vec!["defang", "fang", "unwrap-safelinks", "strip-trackers"],
            "defang",
        )]
    }

    fn detect(&self, input: &str) -> Confidence {
        let lower = input.to_ascii_lowercase();
        if lower.contains("hxxp")
            || lower.contains("[.]")
            || lower.contains("safelinks.protection.outlook.com")
        {
            return Confidence::new(0.88);
        }
        Confidence::NONE
    }

    fn invert_options(&self, options: &mut ToolOptions) -> bool {
        let next = match options.get_str("mode", "defang") {
            "defang" => Some("fang"),
            "fang" => Some("defang"),
            _ => None,
        };
        if let Some(m) = next {
            options.insert("mode", crate::OptionValue::Text(m.to_owned()));
            true
        } else {
            false
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "https://malicious.example.com/login?utm_source=phish&id=42 (203.0.113.10)",
        ))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let text = input.try_to_text()?;
        let mode = options.get_str("mode", "defang");

        match mode {
            "defang" => {
                let out = defang_text(&text);
                Ok(ToolOutput::with_structured(
                    out,
                    json!({ "mode": "defang" }),
                ))
            }
            "fang" => {
                let out = fang_text(&text);
                Ok(ToolOutput::with_structured(out, json!({ "mode": "fang" })))
            }
            "unwrap-safelinks" => {
                let mut unwrapped = Vec::new();
                let mut lines = Vec::new();
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        lines.push(String::new());
                        continue;
                    }
                    let res = unwrap_safelink(trimmed);
                    unwrapped.push(json!({ "original": trimmed, "unwrapped": res }));
                    lines.push(res);
                }
                Ok(ToolOutput::with_structured(
                    lines.join("\n"),
                    json!({ "mode": mode, "items": unwrapped }),
                ))
            }
            "strip-trackers" => {
                let mut cleaned = Vec::new();
                let mut removed_total = 0usize;
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        cleaned.push(String::new());
                        continue;
                    }
                    let (clean_url, removed) = strip_url_trackers(trimmed)?;
                    removed_total += removed;
                    cleaned.push(clean_url);
                }
                Ok(ToolOutput::with_structured(
                    cleaned.join("\n"),
                    json!({ "mode": mode, "removed_params": removed_total }),
                ))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn defang_text(input: &str) -> String {
    let s = input
        .replace("https://", "hxxps[://]")
        .replace("http://", "hxxp[://]")
        .replace("HTTPS://", "HXXPS[://]")
        .replace("HTTP://", "HXXP[://]")
        .replace("ftp://", "fxp[://]")
        .replace("FTP://", "FXP[://]")
        .replace('@', "[@]");
    // Replace dots that sit between domain/IP characters, skipping already-bracketed `[.]`.
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 16);
    for (i, &c) in chars.iter().enumerate() {
        if c == '.' {
            let prev_is_bracket = i > 0 && chars[i - 1] == '[';
            let next_is_bracket = i + 1 < chars.len() && chars[i + 1] == ']';
            let prev_alnum = i > 0 && chars[i - 1].is_ascii_alphanumeric();
            let next_alnum = i + 1 < chars.len() && chars[i + 1].is_ascii_alphanumeric();
            if !prev_is_bracket && !next_is_bracket && prev_alnum && next_alnum {
                out.push_str("[.]");
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn fang_text(input: &str) -> String {
    input
        .replace("hxxps[://]", "https://")
        .replace("hxxp[://]", "http://")
        .replace("HXXPS[://]", "HTTPS://")
        .replace("HXXP[://]", "HTTP://")
        .replace("hxxps://", "https://")
        .replace("hxxp://", "http://")
        .replace("HXXPS://", "HTTPS://")
        .replace("HXXP://", "HTTP://")
        .replace("fxp[://]", "ftp://")
        .replace("FXP[://]", "FTP://")
        .replace("fxp://", "ftp://")
        .replace("[://]", "://")
        .replace("[:]", ":")
        .replace("[.]", ".")
        .replace("(.)", ".")
        .replace("{.}", ".")
        .replace("[dot]", ".")
        .replace("[@]", "@")
        .replace("[at]", "@")
}

fn unwrap_safelink(raw: &str) -> String {
    let fanged = fang_text(raw);
    let Ok(parsed) = Url::parse(&fanged) else {
        return raw.to_owned();
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host.contains("safelinks.protection.outlook.com")
        || host.contains("urldefense.proofpoint.com")
        || host.contains("urldefense.com")
    {
        for (k, v) in parsed.query_pairs() {
            if k.eq_ignore_ascii_case("url") || k.eq_ignore_ascii_case("u") {
                return v.into_owned();
            }
        }
    }
    fanged
}

fn strip_url_trackers(raw: &str) -> ToolResult<(String, usize)> {
    let mut parsed = Url::parse(raw)
        .map_err(|e| ToolError::InvalidInput(format!("invalid URL `{raw}`: {e}")))?;
    let mut kept: Vec<(String, String)> = Vec::new();
    let mut removed = 0usize;
    for (k, v) in parsed.query_pairs() {
        let lower = k.to_ascii_lowercase();
        if TRACKING_PARAMS.contains(&lower.as_str()) || lower.starts_with("utm_") {
            removed += 1;
        } else {
            kept.push((k.into_owned(), v.into_owned()));
        }
    }
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut pairs = parsed.query_pairs_mut();
        pairs.clear();
        for (k, v) in kept {
            pairs.append_pair(&k, &v);
        }
    }
    Ok((parsed.to_string(), removed))
}
