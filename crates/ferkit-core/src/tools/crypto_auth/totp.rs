//! RFC 6238 TOTP & RFC 4226 HOTP Generator (`totp`) with `otpauth://totp/` and `otpauth://hotp/` support.

use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::json;
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OtpType {
    Totp,
    Hotp,
}

impl OtpType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Totp => "totp",
            Self::Hotp => "hotp",
        }
    }
}

/// Generates RFC 6238 2FA TOTP codes (previous / current / next window) and RFC 4226 HOTP
/// codes from Base32 secrets or `otpauth://totp/` / `otpauth://hotp/` URIs.
pub struct TotpTool;

impl Tool for TotpTool {
    fn id(&self) -> &'static str {
        "totp"
    }

    fn name(&self) -> &'static str {
        "TOTP / HOTP 2FA Code Generator"
    }

    fn summary(&self) -> &'static str {
        "Generate RFC 6238 TOTP or RFC 4226 HOTP codes from Base32 or otpauth://totp|hotp/ URI"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["2fa", "otp", "otpauth"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "totp",
            "hotp",
            "2fa",
            "mfa",
            "otp",
            "otpauth",
            "authenticator",
            "base32",
            "rfc6238",
            "rfc4226",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let trimmed = sample.trim();
        if trimmed.starts_with("otpauth://totp/") || trimmed.starts_with("otpauth://hotp/") {
            Confidence::new(0.97)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "OTP Mode",
                "Auto-detect from `otpauth://` URI, or force TOTP (RFC 6238) / HOTP (RFC 4226)",
                vec!["auto", "totp", "hotp"],
                "auto",
            ),
            OptionSpec::select_opt(
                "type",
                "OTP Type Alias",
                "Alias of `mode` used when `mode` is `auto`: force TOTP (RFC 6238) / HOTP (RFC 4226)",
                vec!["auto", "totp", "hotp"],
                "auto",
            ),
            OptionSpec::text_opt(
                "secret",
                "Base32 Secret",
                "Optional Base32 secret used when input is empty (or instead of text input)",
                "",
            )
            .as_secret(),
            OptionSpec::text_opt(
                "uri",
                "otpauth:// URI",
                "Optional otpauth://totp/ or otpauth://hotp/ URI (overrides text input)",
                "",
            )
            .as_secret(),
            OptionSpec::text_opt(
                "issuer",
                "Issuer",
                "Optional issuer name when not specified by the URI",
                "",
            ),
            OptionSpec::text_opt(
                "account",
                "Account",
                "Optional account label when not specified by the URI",
                "",
            ),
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
                "TOTP time step window in seconds (standard is 30s)",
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
                "Optional fixed Unix timestamp in seconds for deterministic TOTP testing (`0` uses current clock)",
                0,
                Some(0),
                None,
            ),
            OptionSpec::int_opt(
                "counter",
                "HOTP Counter",
                "HOTP counter value (RFC 4226); any value >= 0 switches a bare Base32 secret to HOTP (`-1` keeps automatic TOTP)",
                -1,
                Some(-1),
                None,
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
        Some(ToolSample::single("otpauth://totp/FerKit:dev@ferkit.dev?secret=JBSWY3DPEHPK3PXP&issuer=FerKit&digits=6&period=30"))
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
        let mut alg = normalize_algorithm(options.get_str("algorithm", "SHA1"));
        let raw_counter = options.get_i64("counter", -1);
        let counter_provided = raw_counter >= 0;
        let mut counter: u64 = raw_counter.max(0) as u64;
        let mut issuer: Option<String> = non_empty_option(options, "issuer");
        let mut account: Option<String> = non_empty_option(options, "account");
        let mut demo_secret_used = false;
        let mut uri_type: Option<OtpType> = None;

        let uri_option = options.get_str("uri", "").trim().to_owned();
        let secret_option = options.get_str("secret", "").trim().to_owned();
        let uri_input = if !uri_option.is_empty() {
            Some(uri_option)
        } else if trimmed.starts_with("otpauth://") {
            Some(trimmed.to_owned())
        } else {
            None
        };

        let secret_b32 = if let Some(uri) = uri_input {
            let parsed = Url::parse(&uri)
                .map_err(|e| ToolError::InvalidInput(format!("invalid otpauth:// URL: {e}")))?;
            uri_type = match parsed.host_str().map(str::to_ascii_lowercase).as_deref() {
                Some("totp") => Some(OtpType::Totp),
                Some("hotp") => Some(OtpType::Hotp),
                other => {
                    return Err(ToolError::InvalidInput(format!(
                        "unsupported otpauth:// type `{}` (expected `totp` or `hotp`)",
                        other.unwrap_or("<missing>")
                    )));
                }
            };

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
                    "counter" => {
                        counter = v.parse::<u64>().map_err(|_| {
                            ToolError::InvalidInput(format!(
                                "invalid `counter=` value `{v}` in otpauth:// URI"
                            ))
                        })?;
                    }
                    "algorithm" => alg = normalize_algorithm(&v),
                    _ => {}
                }
            }
            if found_secret.is_empty() {
                return Err(ToolError::InvalidInput(
                    "otpauth:// URI is missing `secret=` query parameter".to_owned(),
                ));
            }
            found_secret
        } else if !trimmed.is_empty() {
            trimmed.to_owned()
        } else if !secret_option.is_empty() {
            secret_option
        } else {
            demo_secret_used = true;
            "JBSWY3DPEHPK3PXP".to_owned()
        };

        let mode_option = options.get_str("mode", "auto").to_ascii_lowercase();
        let mode = if mode_option == "auto" {
            options.get_str("type", "auto").to_ascii_lowercase()
        } else {
            mode_option
        };
        let otp_type = match mode.as_str() {
            "totp" => OtpType::Totp,
            "hotp" => OtpType::Hotp,
            "auto" => {
                if let Some(kind) = uri_type {
                    kind
                } else if counter_provided {
                    OtpType::Hotp
                } else {
                    OtpType::Totp
                }
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "mode".to_owned(),
                    reason: format!(
                        "unsupported OTP mode `{other}` (expected auto, totp, or hotp)"
                    ),
                });
            }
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

        let (used_counter, remaining_secs) = match otp_type {
            OtpType::Totp => {
                let step = now_sec / period;
                let remaining = period - (now_sec % period);
                (step, remaining)
            }
            OtpType::Hotp => (counter, 0),
        };

        let prev_code = compute_hotp(&secret_bytes, used_counter.saturating_sub(1), digits, &alg)?;
        let current_code = compute_hotp(&secret_bytes, used_counter, digits, &alg)?;
        let next_code = compute_hotp(&secret_bytes, used_counter.saturating_add(1), digits, &alg)?;
        let uri = build_otpauth_uri(&OtpUriParams {
            otp_type,
            secret: &secret_b32,
            algorithm: &alg,
            digits,
            period,
            counter: used_counter,
            issuer: issuer.as_deref(),
            account: account.as_deref(),
        });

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
            "type": otp_type.as_str(),
            "counter": used_counter,
            "uri": uri,
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn non_empty_option(options: &ToolOptions, key: &str) -> Option<String> {
    let value = options.get_str(key, "").trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn normalize_algorithm(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| *c != '-' && !c.is_ascii_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

struct OtpUriParams<'a> {
    otp_type: OtpType,
    secret: &'a str,
    algorithm: &'a str,
    digits: u32,
    period: u64,
    counter: u64,
    issuer: Option<&'a str>,
    account: Option<&'a str>,
}

fn build_otpauth_uri(params: &OtpUriParams<'_>) -> String {
    let label = match (
        params.issuer.filter(|s| !s.is_empty()),
        params.account.filter(|s| !s.is_empty()),
    ) {
        (Some(iss), Some(acc)) => {
            format!("{}:{}", urlencoding::encode(iss), urlencoding::encode(acc))
        }
        (Some(iss), None) => urlencoding::encode(iss).into_owned(),
        (None, Some(acc)) => urlencoding::encode(acc).into_owned(),
        (None, None) => String::new(),
    };
    let clean_secret: String = params
        .secret
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
        .collect();
    let upper_secret = clean_secret.to_ascii_uppercase();
    let mut uri = format!(
        "otpauth://{}/{}?secret={}",
        params.otp_type.as_str(),
        label,
        urlencoding::encode(&upper_secret)
    );
    if let Some(iss) = params.issuer.filter(|s| !s.is_empty()) {
        uri.push_str(&format!("&issuer={}", urlencoding::encode(iss)));
    }
    uri.push_str(&format!(
        "&digits={}&algorithm={}",
        params.digits, params.algorithm
    ));
    match params.otp_type {
        OtpType::Totp => uri.push_str(&format!("&period={}", params.period)),
        OtpType::Hotp => uri.push_str(&format!("&counter={}", params.counter)),
    }
    uri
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
            out.push(((buffer >> bits_left) & 0xff) as u8);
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
