//! HTTP Basic Authorization Header Encoder & Decoder (`basic-auth`).

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Generates or decodes RFC 7617 HTTP `Authorization: Basic ...` headers.
pub struct BasicAuthTool;

impl Tool for BasicAuthTool {
    fn id(&self) -> &'static str {
        "basic-auth"
    }

    fn name(&self) -> &'static str {
        "HTTP Basic Auth Codec"
    }

    fn summary(&self) -> &'static str {
        "Generate or decode HTTP Authorization: Basic headers from username:password credentials"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["http-basic", "auth-basic"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "basic",
            "auth",
            "authorization",
            "header",
            "http",
            "base64",
            "credentials",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Auto-detect `Basic <token>` vs `user:pass`, or force encode/decode",
            vec!["auto", "encode", "decode"],
            "auto",
        )]
    }

    fn detect(&self, input: &str) -> Confidence {
        let lower = input.trim().to_ascii_lowercase();
        if lower.starts_with("authorization: basic ") || lower.starts_with("basic ") {
            return Confidence::new(0.90);
        }
        Confidence::NONE
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("ferkit_admin:s3cr3t-token"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let trimmed = raw.trim();
        let mode_opt = options.get_str("mode", "auto");

        let mode = if mode_opt == "auto" {
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("authorization:") || lower.starts_with("basic ") {
                "decode"
            } else {
                "encode"
            }
        } else {
            mode_opt
        };

        match mode {
            "encode" => {
                let (user, pass) = if let Some((u, p)) = parse_decode_json_credentials(trimmed) {
                    (u, p)
                } else if let Some((u, p)) = trimmed.split_once(':') {
                    (u.to_owned(), p.to_owned())
                } else {
                    let mut lines = trimmed.lines();
                    let u = lines.next().unwrap_or("").to_owned();
                    let p = lines.next().unwrap_or("").to_owned();
                    (u, p)
                };
                let token = STANDARD.encode(format!("{user}:{pass}").as_bytes());
                let header = format!("Authorization: Basic {token}");
                let curl_flag = format!("-H 'Authorization: Basic {token}'");
                let text = format!("{header}\n\n# cURL\ncurl {curl_flag} https://api.example.com/");
                Ok(ToolOutput::with_structured(
                    text,
                    json!({
                        "mode": "encode",
                        "header": header,
                        "token": token,
                        "username": user,
                    }),
                ))
            }
            "decode" => {
                let mut token = trimmed
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty() && !l.starts_with('#'))
                    .unwrap_or(trimmed);
                if let Some(rest) = token
                    .strip_prefix("Authorization:")
                    .or_else(|| token.strip_prefix("authorization:"))
                {
                    token = rest.trim();
                }
                if let Some(rest) = token
                    .strip_prefix("Basic ")
                    .or_else(|| token.strip_prefix("basic "))
                {
                    token = rest.trim();
                }
                let decoded = STANDARD.decode(token).map_err(|e| {
                    ToolError::InvalidInput(format!("invalid Base64 Basic Auth token: {e}"))
                })?;
                let creds = String::from_utf8(decoded).map_err(|e| {
                    ToolError::InvalidInput(format!("decoded Basic Auth is not valid UTF-8: {e}"))
                })?;
                let (user, pass) = creds.split_once(':').unwrap_or((&creds, ""));
                let structured = json!({
                    "mode": "decode",
                    "username": user,
                    "password": pass,
                    "raw": creds,
                });
                let text = serde_json::to_string_pretty(&structured)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, structured))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

/// Extracts `(username, password)` when `encode` receives JSON output from `basic-auth`'s own
/// `decode` mode (e.g. after clicking `Swap & Flip`), so decode -> encode roundtrips cleanly.
fn parse_decode_json_credentials(trimmed: &str) -> Option<(String, String)> {
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return None;
    }
    let val: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    let obj = val.as_object()?;
    let user = obj.get("username")?.as_str()?;
    let pass = obj.get("password")?.as_str()?;
    Some((user.to_owned(), pass.to_owned()))
}
