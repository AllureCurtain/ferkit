//! HTTP `Cookie` & `Set-Cookie` parser, security auditor & builder (`cookie-parse`).

use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

/// Parses HTTP `Cookie:` and `Set-Cookie:` headers with security flag audits (`Secure`,
/// `HttpOnly`, `SameSite`, `__Host-`/`__Secure-` prefix rules), or builds headers from JSON.
pub struct CookieParseTool;

impl Tool for CookieParseTool {
    fn id(&self) -> &'static str {
        "cookie-parse"
    }

    fn name(&self) -> &'static str {
        "HTTP Cookie & Set-Cookie Tool"
    }

    fn summary(&self) -> &'static str {
        "Parse and audit HTTP Cookie / Set-Cookie headers or build Cookie headers from JSON objects"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Codec
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["cookies", "set-cookie"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "cookie",
            "set-cookie",
            "http",
            "samesite",
            "httponly",
            "secure",
            "session",
            "browser",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let lower = sample.trim().to_ascii_lowercase();
        if lower.starts_with("set-cookie:") || lower.starts_with("cookie:") {
            return Confidence::new(0.92);
        }
        if lower.contains("; httponly") || lower.contains("; samesite=") {
            return Confidence::new(0.86);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Auto-detect Cookie vs Set-Cookie vs JSON, or explicitly choose parse/build mode",
            vec!["auto", "parse-cookie", "parse-set-cookie", "build-cookie"],
            "auto",
        )]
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

        let mode = options.get_str("mode", "auto");
        let effective = if mode == "auto" {
            let lower = trimmed.to_ascii_lowercase();
            if trimmed.starts_with('{') {
                "build-cookie"
            } else if lower.starts_with("set-cookie:")
                || lower.contains("; httponly")
                || lower.contains("; samesite=")
                || lower.contains("; max-age=")
                || lower.contains("; path=")
            {
                "parse-set-cookie"
            } else {
                "parse-cookie"
            }
        } else {
            mode
        };

        match effective {
            "parse-cookie" => {
                let header = trimmed
                    .strip_prefix("Cookie:")
                    .or_else(|| trimmed.strip_prefix("cookie:"))
                    .unwrap_or(trimmed)
                    .trim();
                let mut map = Map::new();
                for pair in header.split(';') {
                    let p = pair.trim();
                    if p.is_empty() {
                        continue;
                    }
                    if let Some((k, v)) = p.split_once('=') {
                        let decoded = urlencoding::decode(v.trim())
                            .map(|c| c.into_owned())
                            .unwrap_or_else(|_| v.trim().to_owned());
                        map.insert(k.trim().to_owned(), Value::String(decoded));
                    }
                }
                let payload = json!({
                    "count": map.len(),
                    "cookies": map,
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "parse-set-cookie" => {
                let mut parsed = Vec::new();
                for line in trimmed.lines() {
                    let l = line.trim();
                    if l.is_empty() {
                        continue;
                    }
                    let body = l
                        .strip_prefix("Set-Cookie:")
                        .or_else(|| l.strip_prefix("set-cookie:"))
                        .unwrap_or(l)
                        .trim();
                    parsed.push(parse_single_set_cookie(body));
                }
                let payload = json!({
                    "count": parsed.len(),
                    "set_cookies": parsed,
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "build-cookie" => {
                let val: Value = serde_json::from_str(trimmed)
                    .map_err(|e| ToolError::InvalidInput(format!("expected JSON object: {e}")))?;
                let map = val.as_object().ok_or_else(|| {
                    ToolError::InvalidInput("JSON input must be a key-value object".into())
                })?;
                let pairs: Vec<String> = map
                    .iter()
                    .map(|(k, v)| {
                        let s = match v {
                            Value::String(st) => st.clone(),
                            other => other.to_string(),
                        };
                        format!("{k}={}", urlencoding::encode(&s))
                    })
                    .collect();
                let header = format!("Cookie: {}", pairs.join("; "));
                Ok(ToolOutput::text(header))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn parse_single_set_cookie(body: &str) -> Value {
    let mut parts = body.split(';');
    let first = parts.next().unwrap_or("").trim();
    let (name, value) = first
        .split_once('=')
        .map(|(k, v)| (k.trim(), v.trim()))
        .unwrap_or((first, ""));

    let mut domain = None::<String>;
    let mut path = None::<String>;
    let mut expires = None::<String>;
    let mut max_age = None::<i64>;
    let mut same_site = None::<String>;
    let mut secure = false;
    let mut http_only = false;
    let mut partitioned = false;

    for attr in parts {
        let a = attr.trim();
        if a.is_empty() {
            continue;
        }
        if let Some((k, v)) = a.split_once('=') {
            match k.trim().to_ascii_lowercase().as_str() {
                "domain" => domain = Some(v.trim().to_owned()),
                "path" => path = Some(v.trim().to_owned()),
                "expires" => expires = Some(v.trim().to_owned()),
                "max-age" => max_age = v.trim().parse().ok(),
                "samesite" => same_site = Some(v.trim().to_owned()),
                _ => {}
            }
        } else {
            match a.to_ascii_lowercase().as_str() {
                "secure" => secure = true,
                "httponly" => http_only = true,
                "partitioned" => partitioned = true,
                _ => {}
            }
        }
    }

    let mut warnings = Vec::new();
    if !secure {
        warnings.push("Missing `Secure` flag (cookie could be sent over plaintext HTTP)");
    }
    if !http_only {
        warnings.push("Missing `HttpOnly` flag (readable by JavaScript via document.cookie)");
    }
    if same_site.is_none() {
        warnings.push("Missing `SameSite` attribute (defaults vary; recommend Lax or Strict)");
    } else if same_site
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("none"))
        && !secure
    {
        warnings.push("`SameSite=None` requires `Secure` flag or browsers will reject the cookie");
    }
    if name.starts_with("__Host-") && (!secure || domain.is_some() || path.as_deref() != Some("/"))
    {
        warnings.push("`__Host-` prefix violation: must set Secure, Path=/, and omit Domain");
    }
    if name.starts_with("__Secure-") && !secure {
        warnings.push("`__Secure-` prefix violation: must set Secure flag");
    }

    json!({
        "name": name,
        "value": value,
        "domain": domain,
        "path": path,
        "expires": expires,
        "max_age": max_age,
        "same_site": same_site,
        "secure": secure,
        "http_only": http_only,
        "partitioned": partitioned,
        "audit_warnings": warnings,
    })
}
