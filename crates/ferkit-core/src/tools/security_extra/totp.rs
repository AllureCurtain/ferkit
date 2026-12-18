//! RFC 6238 TOTP Generator & `otpauth://totp/` Inspector (`totp`).

use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::json;
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

/// Generates RFC 6238 2FA TOTP codes (previous / current / next window) from Base32 or `otpauth://totp/` URIs.
pub struct TotpTool;

impl Tool for TotpTool {
    fn id(&self) -> &'static str {
        "totp"
    }

    fn name(&self) -> &'static str {
        "TOTP / 2FA Code Generator"
    }

    fn summary(&self) -> &'static str {
        "Generate RFC 6238 2FA TOTP codes (previous / current / next window) from Base32 or otpauth:// URI"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["2fa", "otp", "otpauth"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "totp",
            "2fa",
            "mfa",
            "otp",
            "otpauth",
            "authenticator",
            "base32",
            "rfc6238",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        if sample.trim().starts_with("otpauth://totp/") {
            Confidence::new(0.97)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "digits",
                "Digits",
                "Number of OTP digits (overridden if `otpauth://` specifies `digits=`)",
                vec!["6", "8"],
                "6",
            ),
            OptionSpec::int_opt(
                "period",
                "Period (s)",
                "Time step window in seconds (standard is 30s)",
                30,
                Some(5),
                Some(300),
            ),
            OptionSpec::select_opt(
                "algorithm",
                "HMAC Digest",
                "RFC 6238 HMAC hash function",
                vec!["SHA1", "SHA256", "SHA512"],
                "SHA1",
            ),
            OptionSpec::int_opt(
                "timestamp",
                "Unix Time (0 = Now)",
                "Optional fixed Unix timestamp in seconds for deterministic testing (`0` uses current clock)",
                0,
                Some(0),
                None,
            ),
        ]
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

        let mut digits: u32 = options
            .get_str("digits", "6")
            .parse()
            .unwrap_or(6)
            .clamp(6, 8);
        let mut period: u64 = options.get_i64("period", 30).clamp(5, 300) as u64;
        let mut alg = options.get_str("algorithm", "SHA1").to_ascii_uppercase();
        let mut issuer: Option<String> = None;
        let mut account: Option<String> = None;
        let mut demo_secret_used = false;

        let secret_b32 = if trimmed.starts_with("otpauth://") {
            let parsed = Url::parse(trimmed)
                .map_err(|e| ToolError::InvalidInput(format!("invalid otpauth:// URL: {e}")))?;
            match parsed.host_str().map(str::to_ascii_lowercase).as_deref() {
                Some("totp") => {}
                Some("hotp") => {
                    return Err(ToolError::InvalidInput(
                        "HOTP (`otpauth://hotp/...`) counter-based tokens are not supported; expected `otpauth://totp/...`"
                            .to_owned(),
                    ));
                }
                other => {
                    return Err(ToolError::InvalidInput(format!(
                        "unsupported otpauth:// type `{}` (expected `totp`)",
                        other.unwrap_or("<missing>")
                    )));
                }
            }
            let label = urlencoding::decode(parsed.path().trim_start_matches('/'))
                .map(|c| c.into_owned())
                .unwrap_or_default();
            if let Some((iss, acc)) = label.split_once(':') {
                issuer = Some(iss.trim().to_owned());
                account = Some(acc.trim().to_owned());
            } else if !label.is_empty() {
                account = Some(label);
            }

            let mut found_secret = String::new();
            for (k, v) in parsed.query_pairs() {
                match k.as_ref() {
                    "secret" => found_secret = v.into_owned(),
                    "issuer" => issuer = Some(v.into_owned()),
                    "digits" => {
                        if let Ok(d) = v.parse::<u32>() {
                            if d == 6 || d == 8 {
                                digits = d;
                            }
                        }
                    }
                    "period" => {
                        if let Ok(p) = v.parse::<u64>() {
                            period = p.clamp(5, 300);
                        }
                    }
                    "algorithm" => alg = v.to_ascii_uppercase(),
                    _ => {}
                }
            }
            if found_secret.is_empty() {
                return Err(ToolError::InvalidInput(
                    "otpauth:// URI is missing `secret=` query parameter".to_owned(),
                ));
            }
            found_secret
        } else if trimmed.is_empty() {
            demo_secret_used = true;
            "JBSWY3DPEHPK3PXP".to_owned()
        } else {
            trimmed.to_owned()
        };

        let secret_bytes = decode_base32(&secret_b32)?;
        if secret_bytes.is_empty() {
            return Err(ToolError::InvalidInput(
                "decoded Base32 TOTP secret is empty".to_owned(),
            ));
        }

        let fixed_ts = options.get_i64("timestamp", 0);
        let now_sec: u64 = if fixed_ts > 0 {
            fixed_ts as u64
        } else {
            Utc::now().timestamp().max(0) as u64
        };

        let counter = now_sec / period;
        let remaining_secs = period - (now_sec % period);

        let prev_code = compute_hotp(&secret_bytes, counter.saturating_sub(1), digits, &alg)?;
        let current_code = compute_hotp(&secret_bytes, counter, digits, &alg)?;
        let next_code = compute_hotp(&secret_bytes, counter + 1, digits, &alg)?;

        let structured = json!({
            "code": current_code,
            "previous_code": prev_code,
            "next_code": next_code,
            "remaining_seconds": remaining_secs,
            "period": period,
            "digits": digits,
            "algorithm": alg,
            "unix_timestamp": now_sec,
            "issuer": issuer,
            "account": account,
            "demo_secret_used": demo_secret_used,
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn decode_base32(input: &str) -> ToolResult<Vec<u8>> {
    let mut buffer: u32 = 0;
    let mut bits_left: u8 = 0;
    let mut out = Vec::with_capacity(input.len() * 5 / 8);

    for ch in input.chars() {
        if ch.is_ascii_whitespace() || ch == '-' || ch == '=' {
            continue;
        }
        let val: u32 = match ch.to_ascii_uppercase() {
            'A'..='Z' => (ch.to_ascii_uppercase() as u32) - ('A' as u32),
            '2'..='7' => 26 + (ch as u32) - ('2' as u32),
            _ => {
                return Err(ToolError::InvalidInput(format!(
                    "invalid Base32 character `{ch}` in TOTP secret"
                )));
            }
        };
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push(((buffer >> bits_left) & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn compute_hotp(secret: &[u8], counter: u64, digits: u32, alg: &str) -> ToolResult<String> {
    let msg = counter.to_be_bytes();
    let digest: Vec<u8> = match alg {
        "SHA1" => {
            let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(secret)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            mac.update(&msg);
            mac.finalize().into_bytes().to_vec()
        }
        "SHA256" => {
            let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            mac.update(&msg);
            mac.finalize().into_bytes().to_vec()
        }
        "SHA512" => {
            let mut mac = <Hmac<Sha512> as KeyInit>::new_from_slice(secret)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            mac.update(&msg);
            mac.finalize().into_bytes().to_vec()
        }
        other => {
            return Err(ToolError::InvalidOption {
                key: "algorithm".to_owned(),
                reason: format!("unsupported TOTP digest `{other}`"),
            });
        }
    };

    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    let binary = (((digest[offset] & 0x7f) as u32) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    let modulus = 10u32.pow(digits);
    let code = binary % modulus;
    Ok(format!("{code:0width$}", width = digits as usize))
}
