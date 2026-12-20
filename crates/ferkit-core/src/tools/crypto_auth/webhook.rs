//! Payment & API Webhook HMAC Signer & Constant-Time Verifier (`webhook-verify`).

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine;
use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::json;
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::hex_bytes;

/// Signs or constant-time verifies Stripe, GitHub, Slack & Standard Webhooks HMAC payloads.
pub struct WebhookVerifyTool;

impl Tool for WebhookVerifyTool {
    fn id(&self) -> &'static str {
        "webhook-verify"
    }

    fn name(&self) -> &'static str {
        "Webhook Signature Inspector"
    }

    fn summary(&self) -> &'static str {
        "Sign or constant-time verify Stripe, GitHub, Slack & Standard Webhooks HMAC payloads"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["stripe-webhook", "github-webhook", "webhook-sign"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "webhook",
            "stripe",
            "github",
            "slack",
            "svix",
            "hmac",
            "signature",
            "payment",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "provider",
                "Provider Scheme",
                "Webhook signing scheme (`stripe`, `github`, `slack`, or `standard-webhooks`)",
                vec!["stripe", "github", "slack", "standard-webhooks"],
                "stripe",
            ),
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Generate test webhook headers (`sign`) or verify a received signature (`verify`)",
                vec!["sign", "verify"],
                "sign",
            ),
            OptionSpec::text_opt(
                "secret",
                "Webhook Secret",
                "Signing secret (e.g. `whsec_...`)",
                "",
            )
            .as_secret()
            .as_wide(),
            OptionSpec::text_opt(
                "signature_header",
                "Signature Header (Verify)",
                "Received header value (e.g. `t=1735689600,v1=...`, `sha256=...`, `v0=...`, or `v1,...`)",
                "",
            )
            .as_wide(),
            OptionSpec::int_opt(
                "timestamp",
                "Timestamp (0 = Now / Header)",
                "Unix timestamp in seconds used in signed message (`X-Slack-Request-Timestamp` / `webhook-timestamp`)",
                0,
                Some(0),
                None,
            ),
            OptionSpec::text_opt(
                "msg_id",
                "Message ID",
                "`webhook-id` header value for `standard-webhooks`",
                "msg_ferkit_01",
            ),
        ]
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(
            ToolSample::single(
                r#"{"id":"evt_1QFerKit01","object":"event","type":"checkout.session.completed","data":{"amount_total":4900,"currency":"usd"}}"#,
            )
            .with_str_option("secret", "whsec_demo_local_test_secret"),
        )
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let payload = input.try_borrow_text()?;
        let provider = options.get_str("provider", "stripe");
        let mode = options.get_str("mode", "sign");
        let secret = options.get_str("secret", "");
        if secret.is_empty() {
            return Err(ToolError::InvalidOption {
                key: "secret".to_owned(),
                reason: "webhook signing secret must not be empty".to_owned(),
            });
        }
        let sig_header = options.get_str("signature_header", "").trim();
        let opt_ts = options.get_i64("timestamp", 0);
        let msg_id = options.get_str("msg_id", "msg_ferkit_01").trim();

        let ts = if opt_ts > 0 {
            opt_ts
        } else if provider == "stripe" && !sig_header.is_empty() {
            parse_stripe_header(sig_header)
                .0
                .unwrap_or_else(|| Utc::now().timestamp())
        } else {
            Utc::now().timestamp()
        };

        let (header_name, expected_header, expected_mac, signing_string) = match provider {
            "stripe" => {
                let to_sign = format!("{ts}.{payload}");
                let mac = hmac_sha256_raw(secret.as_bytes(), to_sign.as_bytes())?;
                let sig_hex = hex_bytes(&mac);
                (
                    "Stripe-Signature",
                    format!("t={ts},v1={sig_hex}"),
                    mac,
                    to_sign,
                )
            }
            "github" => {
                let mac = hmac_sha256_raw(secret.as_bytes(), payload.as_bytes())?;
                let sig_hex = hex_bytes(&mac);
                (
                    "X-Hub-Signature-256",
                    format!("sha256={sig_hex}"),
                    mac,
                    payload.to_string(),
                )
            }
            "slack" => {
                let to_sign = format!("v0:{ts}:{payload}");
                let mac = hmac_sha256_raw(secret.as_bytes(), to_sign.as_bytes())?;
                let sig_hex = hex_bytes(&mac);
                ("X-Slack-Signature", format!("v0={sig_hex}"), mac, to_sign)
            }
            "standard-webhooks" => {
                let key_bytes =
                    Zeroizing::new(if let Some(b64_part) = secret.strip_prefix("whsec_") {
                        STANDARD
                            .decode(b64_part)
                            .or_else(|_| STANDARD_NO_PAD.decode(b64_part.trim_end_matches('=')))
                            .unwrap_or_else(|_| secret.as_bytes().to_vec())
                    } else {
                        secret.as_bytes().to_vec()
                    });
                let to_sign = format!("{msg_id}.{ts}.{payload}");
                let mac = hmac_sha256_raw(&key_bytes, to_sign.as_bytes())?;
                let sig_b64 = STANDARD.encode(&mac);
                ("webhook-signature", format!("v1,{sig_b64}"), mac, to_sign)
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "provider".to_owned(),
                    reason: format!("unsupported webhook provider `{other}`"),
                });
            }
        };

        if mode == "verify" {
            if sig_header.is_empty() {
                return Err(ToolError::InvalidOption {
                    key: "signature_header".to_owned(),
                    reason: "provide the received signature header to verify".to_owned(),
                });
            }

            let verified = match provider {
                "stripe" => {
                    let (_, v1_sigs) = parse_stripe_header(sig_header);
                    v1_sigs
                        .iter()
                        .any(|candidate| ct_eq_hex(candidate, &expected_mac))
                }
                "github" => {
                    let candidate = sig_header.strip_prefix("sha256=").unwrap_or(sig_header);
                    ct_eq_hex(candidate, &expected_mac)
                }
                "slack" => {
                    let candidate = sig_header.strip_prefix("v0=").unwrap_or(sig_header);
                    ct_eq_hex(candidate, &expected_mac)
                }
                "standard-webhooks" => sig_header.split_ascii_whitespace().any(|part| {
                    let candidate = part.strip_prefix("v1,").unwrap_or(part);
                    ct_eq_b64(candidate, &expected_mac)
                }),
                _ => false,
            };

            let structured = json!({
                "provider": provider,
                "mode": "verify",
                "verified": verified,
                "header_name": header_name,
                "timestamp": ts,
                "expected_header": expected_header,
            });
            let pretty = serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(pretty, structured));
        }

        let structured = json!({
            "provider": provider,
            "mode": "sign",
            "header_name": header_name,
            "header_value": expected_header,
            "timestamp": ts,
            "msg_id": (provider == "standard-webhooks").then_some(msg_id),
            "signed_payload_bytes": signing_string.len(),
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn hmac_sha256_raw(key: &[u8], msg: &[u8]) -> ToolResult<Vec<u8>> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key)
        .map_err(|e| ToolError::Execution(format!("HMAC-SHA256 init error: {e}")))?;
    mac.update(msg);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn parse_stripe_header(header: &str) -> (Option<i64>, Vec<&str>) {
    let mut ts = None;
    let mut sigs = Vec::new();
    for item in header.split(',') {
        if let Some((k, v)) = item.trim().split_once('=') {
            match k.trim() {
                "t" => ts = v.trim().parse::<i64>().ok(),
                "v1" => sigs.push(v.trim()),
                _ => {}
            }
        }
    }
    (ts, sigs)
}

/// Decodes a hex signature (case-insensitive) and compares it in constant time via `subtle`.
fn ct_eq_hex(candidate_hex: &str, expected_mac: &[u8]) -> bool {
    let Ok(decoded) = hex::decode(candidate_hex.trim()) else {
        return false;
    };
    decoded.len() == expected_mac.len() && bool::from(decoded.as_slice().ct_eq(expected_mac))
}

/// Decodes a base64 signature (padded or unpadded) and compares it in constant time via `subtle`.
fn ct_eq_b64(candidate_b64: &str, expected_mac: &[u8]) -> bool {
    let trimmed = candidate_b64.trim();
    let Ok(decoded) = STANDARD
        .decode(trimmed)
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed.trim_end_matches('=')))
    else {
        return false;
    };
    decoded.len() == expected_mac.len() && bool::from(decoded.as_slice().ct_eq(expected_mac))
}
