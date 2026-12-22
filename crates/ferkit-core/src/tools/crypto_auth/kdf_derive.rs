//! Key Derivation Functions (`kdf-derive`):
//! PBKDF2-HMAC-SHA256 / SHA512, HKDF-SHA256 / SHA512, Scrypt, and Argon2id raw key derivation.

use argon2::{Algorithm as Argon2Alg, Argon2, Params as Argon2Params, Version};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use hkdf::Hkdf;
use pbkdf2::pbkdf2_hmac;
use scrypt::{scrypt, Params as ScryptParams};
use serde_json::json;
use sha2::{Sha256, Sha512};
use zeroize::Zeroizing;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Derives deterministic cryptographic keys using PBKDF2, HKDF, Scrypt, or Argon2id.
pub struct KdfDeriveTool;

impl Tool for KdfDeriveTool {
    fn id(&self) -> &'static str {
        "kdf-derive"
    }

    fn name(&self) -> &'static str {
        "KDF Key Derivation (PBKDF2/HKDF/Scrypt)"
    }

    fn summary(&self) -> &'static str {
        "Derive raw keys in hex/Base64 using PBKDF2-SHA256/512, HKDF-SHA256/512, Scrypt, or Argon2id"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["kdf", "pbkdf2", "hkdf", "scrypt"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "kdf", "pbkdf2", "hkdf", "scrypt", "argon2id", "derive", "salt", "key",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "algorithm",
                "Algorithm",
                "Key derivation function",
                vec![
                    "pbkdf2-sha256",
                    "pbkdf2-sha512",
                    "hkdf-sha256",
                    "hkdf-sha512",
                    "scrypt",
                    "argon2id",
                ],
                "pbkdf2-sha256",
            ),
            OptionSpec::text_opt(
                "salt",
                "Salt",
                "Salt string (or prefix `hex:` for raw hex salt bytes)",
                "",
            ),
            OptionSpec::text_opt(
                "info",
                "HKDF Info",
                "Application context info string (HKDF only)",
                "",
            )
            .as_compact(),
            OptionSpec::int_opt(
                "iterations",
                "Iterations / Cost",
                "PBKDF2 iterations (1..=1000000), Scrypt log_n (10..=17), or Argon2id time cost (1..=20)",
                100_000,
                Some(1),
                Some(1_000_000),
            ),
            OptionSpec::int_opt(
                "key_length",
                "Derived Bytes",
                "Derived key length in bytes (16..=128)",
                32,
                Some(16),
                Some(128),
            ),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(
            ToolSample::single("correct-horse-battery-staple")
                .with_str_option("salt", "demo-salt-value")
                .with_str_option("info", "demo-context"),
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
        let secret = Zeroizing::new(input.try_to_bytes()?);
        let alg = options.get_str("algorithm", "pbkdf2-sha256");
        let salt_str = options.get_str("salt", "");
        let info = options.get_str("info", "");
        let iterations = options.get_i64("iterations", 100_000);
        let key_len = options.get_i64("key_length", 32).clamp(16, 128) as usize;

        let salt = parse_salt(salt_str)?;
        if salt.is_empty() && !matches!(alg, "hkdf-sha256" | "hkdf-sha512") {
            return Err(ToolError::InvalidOption {
                key: "salt".to_owned(),
                reason: format!("`{alg}` requires an explicit non-empty salt"),
            });
        }
        let mut derived = Zeroizing::new(vec![0u8; key_len]);

        let mut effective_iterations: Option<u32> = None;
        match alg {
            "pbkdf2-sha256" => {
                let rounds = iterations.clamp(1, 1_000_000) as u32;
                effective_iterations = Some(rounds);
                pbkdf2_hmac::<Sha256>(&secret, &salt, rounds, &mut derived);
            }
            "pbkdf2-sha512" => {
                let rounds = iterations.clamp(1, 1_000_000) as u32;
                effective_iterations = Some(rounds);
                pbkdf2_hmac::<Sha512>(&secret, &salt, rounds, &mut derived);
            }
            "hkdf-sha256" => {
                let salt_opt = (!salt.is_empty()).then_some(salt.as_slice());
                let hk = Hkdf::<Sha256>::new(salt_opt, &secret);
                hk.expand(info.as_bytes(), &mut derived)
                    .map_err(|e| ToolError::Execution(format!("HKDF-SHA256 expand failed: {e}")))?;
            }
            "hkdf-sha512" => {
                let salt_opt = (!salt.is_empty()).then_some(salt.as_slice());
                let hk = Hkdf::<Sha512>::new(salt_opt, &secret);
                hk.expand(info.as_bytes(), &mut derived)
                    .map_err(|e| ToolError::Execution(format!("HKDF-SHA512 expand failed: {e}")))?;
            }
            "scrypt" => {
                // Allow passing either log_n directly (10..=17) or default to log_n=14 (N=16384).
                let log_n = if (10..=17).contains(&iterations) {
                    iterations as u8
                } else {
                    14
                };
                effective_iterations = Some(u32::from(log_n));
                let params = ScryptParams::new(log_n, 8, 1)
                    .map_err(|e| ToolError::Execution(format!("Scrypt params invalid: {e}")))?;
                scrypt(&secret, &salt, &params, &mut derived)
                    .map_err(|e| ToolError::Execution(format!("Scrypt derivation failed: {e}")))?;
            }
            "argon2id" => {
                if salt.len() < 8 {
                    return Err(ToolError::InvalidOption {
                        key: "salt".to_owned(),
                        reason: "Argon2id requires at least 8 bytes of salt".to_owned(),
                    });
                }
                // Allow passing explicit Argon2id time cost (1..=20); fall back to OWASP default 2
                // when `iterations` still holds the PBKDF2 default (100_000).
                let t_cost = if (1..=20).contains(&iterations) {
                    iterations as u32
                } else {
                    2
                };
                effective_iterations = Some(t_cost);
                let params = Argon2Params::new(19 * 1024, t_cost, 1, Some(key_len))
                    .map_err(|e| ToolError::Execution(format!("Argon2id params invalid: {e}")))?;
                let argon2 = Argon2::new(Argon2Alg::Argon2id, Version::V0x13, params);
                argon2
                    .hash_password_into(&secret, &salt, &mut derived)
                    .map_err(|e| {
                        ToolError::Execution(format!("Argon2id derivation failed: {e}"))
                    })?;
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "algorithm".to_owned(),
                    reason: format!("unsupported KDF algorithm `{other}`"),
                });
            }
        }

        let hex_key = hex::encode(&derived);
        let b64_key = STANDARD.encode(&derived);
        let structured = json!({
            "algorithm": alg,
            "iterations": effective_iterations,
            "key_bytes": key_len,
            "key_bits": key_len * 8,
            "salt_hex": hex::encode(&salt),
            "derived_hex": hex_key,
            "derived_base64": b64_key,
        });

        let text = format!(
            "Algorithm : {alg}\nLength    : {key_len} bytes ({} bits)\nHex       : {hex_key}\nBase64    : {b64_key}",
            key_len * 8
        );
        Ok(ToolOutput::with_structured(text, structured))
    }
}

fn parse_salt(raw: &str) -> ToolResult<Vec<u8>> {
    if let Some(hex_part) = raw.strip_prefix("hex:") {
        hex::decode(hex_part.trim()).map_err(|e| ToolError::InvalidOption {
            key: "salt".to_owned(),
            reason: format!("invalid hex salt: {e}"),
        })
    } else {
        Ok(raw.as_bytes().to_vec())
    }
}
