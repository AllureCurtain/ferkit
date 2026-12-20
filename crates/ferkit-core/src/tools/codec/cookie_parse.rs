//! HTTP `Cookie` & `Set-Cookie` parser, security auditor & builder (`cookie-parse`).

use cookie::Cookie;
use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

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

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("Set-Cookie: session_id=fk_98a7b6c5; Path=/; Domain=ferkit.dev; Max-Age=86400; Secure; HttpOnly; SameSite=Lax"))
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
                for parsed_cookie in Cookie::split_parse(header).flatten() {
                    let name = parsed_cookie.name().to_owned();
                    let raw_value = parsed_cookie.value();
                    let decoded = urlencoding::decode(raw_value)
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|_| raw_value.to_owned());
                    map.insert(name, Value::String(decoded));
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
                    parsed.push(parse_single_set_cookie(body)?);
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

fn parse_single_set_cookie(body: &str) -> ToolResult<Value> {
    let cookie = Cookie::parse(body)
        .map_err(|e| ToolError::InvalidInput(format!("invalid Set-Cookie header: {e}")))?;

    let name = cookie.name().to_owned();
    let value = cookie.value().to_owned();
    // `cookie` strips the leading dot from `Domain`; keep the attribute as sent.
    let domain = if cookie.domain().is_some() {
        raw_attribute_value(body, "domain").or_else(|| cookie.domain().map(str::to_owned))
    } else {
        None
    };
    let path = cookie.path().map(str::to_owned);
    // Keep the original `Expires` attribute text (RFC 1123-ish as sent).
    let expires = raw_attribute_value(body, "expires").or_else(|| {
        cookie.expires_datetime().and_then(|dt| {
            dt.format(&cookie::time::format_description::well_known::Rfc2822)
                .ok()
        })
    });
    let max_age = cookie.max_age().map(|age| age.whole_seconds());
    let same_site = cookie
        .same_site()
        .map(|s| raw_attribute_value(body, "samesite").unwrap_or_else(|| s.to_string()));
    let secure = cookie.secure().unwrap_or(false);
    let http_only = cookie.http_only().unwrap_or(false);
    let partitioned = cookie.partitioned().unwrap_or(false);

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

    Ok(json!({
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
    }))
}

fn raw_attribute_value(body: &str, attribute: &str) -> Option<String> {
    body.split(';')
        .skip(1)
        .filter_map(|part| {
            let (key, value) = part.split_once('=')?;
            key.trim()
                .eq_ignore_ascii_case(attribute)
                .then(|| value.trim().to_owned())
        })
        .last()
}
