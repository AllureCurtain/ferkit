//! HTTP Headers Parser, `Set-Cookie` Inspector & OWASP Security Auditor (`http-headers`).

use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Parses raw HTTP headers, inspects `Set-Cookie` flags, and audits HSTS, CSP, CORS, framing & cookies.
pub struct HttpHeadersTool;

impl Tool for HttpHeadersTool {
    fn id(&self) -> &'static str {
        "http-headers"
    }

    fn name(&self) -> &'static str {
        "HTTP Headers & Security Audit"
    }

    fn summary(&self) -> &'static str {
        "Parse raw HTTP headers, inspect Set-Cookie flags, and audit HSTS, CSP, CORS & framing headers"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::NetworkWeb
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["headers", "security-headers"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "http", "headers", "csp", "hsts", "cors", "cookie", "security", "owasp",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let first = sample.lines().next().unwrap_or("").trim();
        if first.starts_with("HTTP/1.1 ")
            || first.starts_with("HTTP/2 ")
            || first.starts_with("HTTP/3 ")
        {
            return Confidence::new(0.92);
        }
        let mut header_hits = 0usize;
        for line in sample.lines().take(20) {
            let lower = line.trim().to_ascii_lowercase();
            if [
                "content-type:",
                "cache-control:",
                "strict-transport-security:",
                "content-security-policy:",
                "set-cookie:",
                "access-control-allow-origin:",
                "x-frame-options:",
                "x-content-type-options:",
            ]
            .iter()
            .any(|p| lower.starts_with(p))
            {
                header_hits += 1;
            }
        }
        if header_hits >= 2 {
            Confidence::new(0.88)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::bool_opt(
            "security_audit",
            "Security Audit",
            "Include OWASP response security header findings (HSTS, CSP, X-Frame-Options, X-Content-Type-Options, Cookies)",
            true,
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("HTTP/2 200\ncontent-type: application/json; charset=utf-8\ncache-control: no-store\naccess-control-allow-origin: *\nset-cookie: session_id=fk_live_98a7b6c5; Path=/; Secure; HttpOnly; SameSite=Lax"))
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
            return Err(ToolError::InvalidInput(
                "HTTP header block is empty".to_owned(),
            ));
        }

        let run_audit = options.get_bool("security_audit", true);
        let mut status_or_request_line: Option<String> = None;
        let mut headers_map = Map::new();
        let mut cookies = Vec::new();
        let mut parsed_cookies = Vec::new();

        for (idx, line) in trimmed.lines().enumerate() {
            let t = line.trim();
            if t.is_empty() {
                break;
            }
            if idx == 0 && !t.contains(':') && (t.starts_with("HTTP/") || t.contains(" HTTP/")) {
                status_or_request_line = Some(t.to_owned());
                continue;
            }
            if let Some((k, v)) = t.split_once(':') {
                let name = k.trim().to_ascii_lowercase();
                let val = v.trim().to_owned();
                if name == "set-cookie" {
                    let info = parse_set_cookie(&val);
                    cookies.push(info.to_json());
                    parsed_cookies.push(info);
                }
                match headers_map.get_mut(&name) {
                    Some(Value::Array(arr)) => arr.push(Value::String(val)),
                    Some(prev) => {
                        let old = prev.take();
                        *prev = Value::Array(vec![old, Value::String(val)]);
                    }
                    None => {
                        headers_map.insert(name, Value::String(val));
                    }
                }
            }
        }

        let mut audit = Vec::new();
        if run_audit {
            let hsts = header_values(&headers_map, "strict-transport-security");
            if hsts.is_empty() {
                audit.push(json!({
                    "header": "strict-transport-security",
                    "severity": "warning",
                    "recommendation": "Add `max-age=63072000; includeSubDomains; preload` on HTTPS endpoints"
                }));
            }

            let csp = header_values(&headers_map, "content-security-policy");
            if csp.is_empty() {
                audit.push(json!({
                    "header": "content-security-policy",
                    "severity": "warning",
                    "recommendation": "Define a strict Content-Security-Policy to mitigate XSS"
                }));
            }

            let has_frame_ancestors = csp
                .iter()
                .any(|v| v.to_ascii_lowercase().contains("frame-ancestors"));
            let xfo = header_values(&headers_map, "x-frame-options");
            if xfo.is_empty() && !has_frame_ancestors {
                audit.push(json!({
                    "header": "x-frame-options",
                    "severity": "warning",
                    "recommendation": "Set `X-Frame-Options: DENY` (or CSP `frame-ancestors 'none'`) to prevent clickjacking"
                }));
            }

            let xcto = header_values(&headers_map, "x-content-type-options");
            if !xcto.iter().any(|v| v.eq_ignore_ascii_case("nosniff")) {
                audit.push(json!({
                    "header": "x-content-type-options",
                    "severity": "info",
                    "recommendation": "Set `X-Content-Type-Options: nosniff`"
                }));
            }

            let acao = header_values(&headers_map, "access-control-allow-origin");
            let acac = header_values(&headers_map, "access-control-allow-credentials");
            if acao.contains(&"*") && acac.iter().any(|v| v.eq_ignore_ascii_case("true")) {
                audit.push(json!({
                    "header": "access-control-allow-origin",
                    "severity": "high",
                    "recommendation": "Wildcard `*` CORS origin combined with `Allow-Credentials: true` is insecure/invalid"
                }));
            }

            for cookie in &parsed_cookies {
                let mut missing = Vec::new();
                if !cookie.secure {
                    missing.push("Secure");
                }
                if !cookie.http_only {
                    missing.push("HttpOnly");
                }
                if cookie.same_site.is_none() {
                    missing.push("SameSite");
                }
                if !missing.is_empty() {
                    audit.push(json!({
                        "header": "set-cookie",
                        "cookie": cookie.name,
                        "severity": if !cookie.secure || !cookie.http_only { "warning" } else { "info" },
                        "recommendation": format!(
                            "Cookie `{}` is missing recommended security attribute(s): {}",
                            cookie.name,
                            missing.join(", ")
                        )
                    }));
                } else if cookie
                    .same_site
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("none"))
                    && !cookie.secure
                {
                    audit.push(json!({
                        "header": "set-cookie",
                        "cookie": cookie.name,
                        "severity": "high",
                        "recommendation": format!(
                            "Cookie `{}` sets `SameSite=None` without `Secure` (browsers reject this)",
                            cookie.name
                        )
                    }));
                }
            }
        }

        let structured = json!({
            "start_line": status_or_request_line,
            "header_count": headers_map.len(),
            "headers": headers_map,
            "cookies": cookies,
            "security_audit": run_audit.then_some(audit),
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn header_values<'a>(headers: &'a Map<String, Value>, key: &str) -> Vec<&'a str> {
    match headers.get(key) {
        Some(Value::String(s)) => vec![s.as_str()],
        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

struct CookieInfo {
    name: String,
    value_preview: String,
    secure: bool,
    http_only: bool,
    same_site: Option<String>,
    domain: Option<String>,
    path: Option<String>,
}

impl CookieInfo {
    fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "value_preview": self.value_preview,
            "secure": self.secure,
            "http_only": self.http_only,
            "same_site": self.same_site,
            "domain": self.domain,
            "path": self.path,
        })
    }
}

fn parse_set_cookie(raw: &str) -> CookieInfo {
    let mut parts = raw.split(';');
    let first = parts.next().unwrap_or("").trim();
    let (name, value) = first.split_once('=').unwrap_or((first, ""));
    let mut secure = false;
    let mut http_only = false;
    let mut same_site: Option<String> = None;
    let mut path: Option<String> = None;
    let mut domain: Option<String> = None;

    for attr in parts {
        let t = attr.trim();
        if t.eq_ignore_ascii_case("secure") {
            secure = true;
        } else if t.eq_ignore_ascii_case("httponly") {
            http_only = true;
        } else if let Some((ak, av)) = t.split_once('=') {
            match ak.trim().to_ascii_lowercase().as_str() {
                "samesite" => same_site = Some(av.trim().to_owned()),
                "path" => path = Some(av.trim().to_owned()),
                "domain" => domain = Some(av.trim().to_owned()),
                _ => {}
            }
        }
    }

    // UTF-8 safe truncation by Unicode scalar values instead of raw byte index.
    let value_preview = if value.chars().count() > 24 {
        let prefix: String = value.chars().take(24).collect();
        format!("{prefix}...")
    } else {
        value.to_owned()
    };

    CookieInfo {
        name: name.trim().to_owned(),
        value_preview,
        secure,
        http_only,
        same_site,
        domain,
        path,
    }
}
