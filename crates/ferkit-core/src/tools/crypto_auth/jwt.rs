//! Real-time JWT inspection (`Header.Payload.Signature`), expiration & `nbf` validation,
//! and local signature verification across HMAC (`HS256/384/512`), RSA (`RS256/384/512`, `PS256/384/512`),
//! ECDSA (`ES256/384`), and EdDSA (`Ed25519`) via `jsonwebtoken` + RustCrypto.

use std::str::FromStr;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{TimeZone, Utc};
use jsonwebtoken::{Algorithm, DecodingKey};
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Decodes JWT header/payload claims, formats `exp`/`iat`/`nbf` with human-readable relative
/// countdowns, and verifies symmetric HMAC secrets or asymmetric PEM public keys locally.
pub struct JwtDecodeTool;

impl Tool for JwtDecodeTool {
    fn id(&self) -> &'static str {
        "jwt-decode"
    }

    fn name(&self) -> &'static str {
        "JWT Decoder & Verifier"
    }

    fn summary(&self) -> &'static str {
        "Inspect JWT claims & countdowns, and verify HS256/384/512, RS256/PS256, ES256/384, or EdDSA signatures"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jwt"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "jwt", "token", "bearer", "oauth", "oidc", "hs256", "rs256", "es256", "eddsa", "claims",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let token = strip_bearer(sample);
        let mut parts = token.split('.');
        let (Some(h), Some(p), Some(_sig), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Confidence::NONE;
        };
        if h.starts_with("eyJ")
            && p.starts_with("eyJ")
            && !h.contains(char::is_whitespace)
            && !p.contains(char::is_whitespace)
        {
            Confidence::new(0.98)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "secret",
                "Secret or Public Key PEM",
                "HMAC secret (for HS*) or RSA/EC/Ed25519 PEM public key (for RS*/PS*/ES*/EdDSA)",
                "",
            )
            .as_secret()
            .as_wide(),
            OptionSpec::select_opt(
                "algorithm",
                "Expected Algorithm",
                "Pin expected JWT `alg` during verification (`auto` uses token header but blocks `none` and PEM-as-HMAC confusion)",
                vec![
                    "auto", "HS256", "HS384", "HS512", "RS256", "RS384", "RS512", "PS256",
                    "PS384", "PS512", "ES256", "ES384", "EdDSA",
                ],
                "auto",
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
        Some(ToolSample::single("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkZlcktpdCBEZXYiLCJpYXQiOjE3MzQzNjAwMDAsImV4cCI6MTg5MzQ1NjAwMH0.7M9p3u7s_5S_8rX9N6F1Z3kY-p1Q2w3E4r5T6y7U8i9"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let token = strip_bearer(&raw);
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err(ToolError::InvalidInput(format!(
                "expected 3 dot-separated JWT segments, found {}",
                parts.len()
            )));
        }

        let header = decode_jwt_segment(parts[0], "header")?;
        let payload = decode_jwt_segment(parts[1], "payload")?;
        let signature_raw = parts[2];

        let now_ts = Utc::now().timestamp();
        let exp_ts = payload.get("exp").and_then(Value::as_i64);
        let iat_ts = payload.get("iat").and_then(Value::as_i64);
        let nbf_ts = payload.get("nbf").and_then(Value::as_i64);

        // Per RFC 7519 Section 4.1.4/4.1.5: expired when now >= exp; not yet valid when now < nbf.
        let expired = exp_ts.map(|exp| now_ts >= exp);
        let not_yet_valid = nbf_ts.map(|nbf| now_ts < nbf);
        let exp_status = exp_ts.map(|exp| format_relative_delta(exp - now_ts));
        let nbf_status = nbf_ts.map(|nbf| {
            if now_ts < nbf {
                format!(
                    "not yet valid (active in {})",
                    format_span((nbf - now_ts).unsigned_abs())
                )
            } else {
                format!(
                    "active (since {} ago)",
                    format_span((now_ts - nbf).unsigned_abs())
                )
            }
        });

        let secret = options.get_str("secret", "").trim();
        let pinned_alg = options.get_str("algorithm", "auto");
        let signature_verified = if !secret.is_empty() {
            let header_alg = header.get("alg").and_then(Value::as_str).ok_or_else(|| {
                ToolError::InvalidInput("JWT header is missing required `alg` string".to_owned())
            })?;
            Some(verify_jwt_signature(
                header_alg,
                pinned_alg,
                parts[0],
                parts[1],
                signature_raw,
                secret,
            )?)
        } else {
            None
        };

        let mut timestamps = serde_json::Map::new();
        if let Some(ts) = iat_ts {
            if let Some(iso) = format_unix_sec(ts) {
                timestamps.insert("iat_utc".to_owned(), Value::String(iso));
            }
        }
        if let Some(ts) = nbf_ts {
            if let Some(iso) = format_unix_sec(ts) {
                timestamps.insert("nbf_utc".to_owned(), Value::String(iso));
            }
            if let Some(rel) = &nbf_status {
                timestamps.insert("nbf_relative".to_owned(), Value::String(rel.clone()));
            }
        }
        if let Some(ts) = exp_ts {
            if let Some(iso) = format_unix_sec(ts) {
                timestamps.insert("exp_utc".to_owned(), Value::String(iso));
            }
            if let Some(rel) = &exp_status {
                timestamps.insert("exp_relative".to_owned(), Value::String(rel.clone()));
            }
        }

        let structured = json!({
            "header": header,
            "payload": payload,
            "signature": signature_raw,
            "expired": expired,
            "not_yet_valid": not_yet_valid,
            "expiration_status": exp_status,
            "nbf_status": nbf_status,
            "signature_verified": signature_verified,
            "timestamps": timestamps,
        });

        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn verify_jwt_signature(
    header_alg: &str,
    pinned_alg: &str,
    header_b64: &str,
    payload_b64: &str,
    sig_b64: &str,
    key_input: &str,
) -> ToolResult<bool> {
    if header_alg.eq_ignore_ascii_case("none") {
        return Err(ToolError::InvalidInput(
            "refusing to verify unsigned JWT with `alg: none`".to_owned(),
        ));
    }

    let alg_str = if pinned_alg == "auto" {
        header_alg
    } else {
        if !header_alg.eq_ignore_ascii_case(pinned_alg) {
            return Err(ToolError::InvalidInput(format!(
                "JWT algorithm mismatch: header specifies `{header_alg}`, expected `{pinned_alg}`"
            )));
        }
        pinned_alg
    };

    let _ = jsonwebtoken::crypto::rust_crypto::DEFAULT_PROVIDER.install_default();
    let alg = Algorithm::from_str(alg_str).map_err(|_| ToolError::InvalidOption {
        key: "algorithm".to_owned(),
        reason: format!("unsupported JWT `alg`: `{alg_str}`"),
    })?;

    let normalized_pem = Zeroizing::new(key_input.replace("\\n", "\n"));
    let secret_bytes = Zeroizing::new(key_input.as_bytes().to_vec());
    let looks_like_pem = normalized_pem.contains("-----BEGIN ")
        && (normalized_pem.contains("PUBLIC KEY-----")
            || normalized_pem.contains("CERTIFICATE-----"));

    let decoding_key = match alg {
        Algorithm::HS256 | Algorithm::HS384 | Algorithm::HS512 => {
            if looks_like_pem && pinned_alg == "auto" {
                return Err(ToolError::InvalidOption {
                    key: "secret".to_owned(),
                    reason: format!(
                        "refusing to use a PEM public key/certificate as an HMAC secret for `{alg_str}` (algorithm confusion guard); pin `algorithm` if intended"
                    ),
                });
            }
            DecodingKey::from_secret(&secret_bytes).map_err(|e| ToolError::InvalidOption {
                key: "secret".to_owned(),
                reason: format!("invalid HMAC secret: {e}"),
            })?
        }
        Algorithm::RS256
        | Algorithm::RS384
        | Algorithm::RS512
        | Algorithm::PS256
        | Algorithm::PS384
        | Algorithm::PS512 => {
            DecodingKey::from_rsa_pem(normalized_pem.as_bytes()).map_err(|e| {
                ToolError::InvalidOption {
                    key: "secret".to_owned(),
                    reason: format!("invalid RSA public key PEM: {e}"),
                }
            })?
        }
        Algorithm::ES256 | Algorithm::ES384 => DecodingKey::from_ec_pem(normalized_pem.as_bytes())
            .map_err(|e| ToolError::InvalidOption {
                key: "secret".to_owned(),
                reason: format!("invalid EC public key PEM: {e}"),
            })?,
        Algorithm::EdDSA => DecodingKey::from_ed_pem(normalized_pem.as_bytes()).map_err(|e| {
            ToolError::InvalidOption {
                key: "secret".to_owned(),
                reason: format!("invalid Ed25519 public key PEM: {e}"),
            }
        })?,
        other => {
            return Err(ToolError::InvalidOption {
                key: "secret".to_owned(),
                reason: format!("unsupported JWT algorithm `{other:?}`"),
            });
        }
    };

    let signing_input = format!("{header_b64}.{payload_b64}");
    jsonwebtoken::crypto::verify(sig_b64, signing_input.as_bytes(), &decoding_key, alg)
        .map_err(|e| ToolError::InvalidInput(format!("JWT signature verification error: {e}")))
}

fn format_span(abs: u64) -> String {
    let days = abs / 86_400;
    let hours = (abs % 86_400) / 3_600;
    let mins = (abs % 3_600) / 60;
    let secs = abs % 60;

    if days > 0 {
        format!("{days}d {hours}h {mins}m")
    } else if hours > 0 {
        format!("{hours}h {mins}m {secs}s")
    } else if mins > 0 {
        format!("{mins}m {secs}s")
    } else {
        format!("{secs}s")
    }
}

fn format_relative_delta(delta_secs: i64) -> String {
    let span = format_span(delta_secs.unsigned_abs());
    if delta_secs > 0 {
        format!("valid (expires in {span})")
    } else if delta_secs == 0 {
        "expired (0s ago)".to_owned()
    } else {
        format!("expired ({span} ago)")
    }
}

fn strip_bearer(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("bearer "))
    {
        trimmed[7..].trim()
    } else {
        trimmed
    }
}

fn decode_b64url_lenient(segment: &str) -> Result<Vec<u8>, base64::DecodeError> {
    let clean = segment.trim_end_matches('=');
    URL_SAFE_NO_PAD.decode(clean)
}

fn decode_jwt_segment(segment: &str, name: &str) -> ToolResult<Value> {
    let bytes = decode_b64url_lenient(segment)
        .map_err(|e| ToolError::InvalidInput(format!("invalid JWT {name} base64url: {e}")))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| ToolError::InvalidInput(format!("invalid JWT {name} JSON: {e}")))
}

fn format_unix_sec(sec: i64) -> Option<String> {
    Utc.timestamp_opt(sec, 0).single().map(|dt| dt.to_rfc3339())
}
