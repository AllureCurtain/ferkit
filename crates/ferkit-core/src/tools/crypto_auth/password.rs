//! Password Hasher & Verifier (`password-hash`: Argon2id & Bcrypt).

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::Argon2;
use serde_json::json;
use zeroize::Zeroizing;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Hashes or verifies passwords locally using Argon2id (PHC) or Bcrypt.
pub struct PasswordHashTool;

impl Tool for PasswordHashTool {
    fn id(&self) -> &'static str {
        "password-hash"
    }

    fn name(&self) -> &'static str {
        "Password Hash (Argon2id & Bcrypt)"
    }

    fn summary(&self) -> &'static str {
        "Hash or verify passwords locally using Argon2id (PHC) or Bcrypt"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["bcrypt", "argon2", "argon2id"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "password", "argon2", "argon2id", "bcrypt", "phc", "hash", "verify", "auth",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if !s.contains('\n')
            && s.len() < 256
            && (s.starts_with("$argon2id$")
                || s.starts_with("$argon2i$")
                || s.starts_with("$argon2d$")
                || s.starts_with("$2b$")
                || s.starts_with("$2a$")
                || s.starts_with("$2y$"))
        {
            Confidence::new(0.94)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Generate a new salted password hash or verify against an existing hash",
                vec!["hash", "verify"],
                "hash",
            ),
            OptionSpec::select_opt(
                "algorithm",
                "Algorithm",
                "Password KDF algorithm (`argon2id` recommended by OWASP)",
                vec!["argon2id", "bcrypt"],
                "argon2id",
            ),
            OptionSpec::int_opt(
                "bcrypt_cost",
                "Bcrypt Cost",
                "Work factor exponent for Bcrypt (4..=15)",
                10,
                Some(4),
                Some(15),
            ),
            OptionSpec::text_opt(
                "verify_against",
                "Target Hash / Password (Verify)",
                "PHC/Bcrypt hash (or candidate password if input is the hash) when `mode=verify`",
                "",
            )
            .as_secret()
            .as_wide(),
        ]
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("correct-horse-battery-staple"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let primary = Zeroizing::new(raw.trim_end_matches(['\r', '\n']).to_owned());
        let mode = options.get_str("mode", "hash");
        let alg = options.get_str("algorithm", "argon2id");
        let cost = options.get_i64("bcrypt_cost", 10).clamp(4, 15) as u32;
        let companion_raw = Zeroizing::new(options.get_str("verify_against", "").to_owned());

        let looks_like_hash = |s: &str| {
            let t = s.trim();
            t.starts_with("$argon2")
                || t.starts_with("$2b$")
                || t.starts_with("$2a$")
                || t.starts_with("$2y$")
        };

        if mode == "verify" || (looks_like_hash(primary.as_str()) && !companion_raw.is_empty()) {
            // Preserve exact leading/trailing spaces in candidate passwords; only trim the PHC/Bcrypt hash.
            let (password, target_hash) = if looks_like_hash(primary.as_str()) {
                (companion_raw.as_str(), primary.trim())
            } else {
                (primary.as_str(), companion_raw.trim())
            };

            if target_hash.is_empty() {
                return Err(ToolError::InvalidOption {
                    key: "verify_against".to_owned(),
                    reason: "provide a `$argon2...` or `$2b$...` hash in `verify_against` (or paste the hash as input and candidate password in `verify_against`)".to_owned(),
                });
            }

            let (matched, detected_alg) = if target_hash.starts_with("$argon2") {
                let parsed = PasswordHash::new(target_hash).map_err(|e| {
                    ToolError::InvalidInput(format!("invalid Argon2 PHC hash string: {e}"))
                })?;
                let ok = Argon2::default()
                    .verify_password(password.as_bytes(), &parsed)
                    .is_ok();
                (ok, "argon2")
            } else if target_hash.starts_with("$2") {
                let ok = bcrypt::verify(password, target_hash)
                    .map_err(|e| ToolError::InvalidInput(format!("invalid Bcrypt hash: {e}")))?;
                (ok, "bcrypt")
            } else {
                return Err(ToolError::InvalidInput(
                    "unrecognized password hash prefix (expected `$argon2...` or `$2a$/$2b$/$2y$...`)"
                        .to_owned(),
                ));
            };

            let structured = json!({
                "mode": "verify",
                "algorithm": detected_alg,
                "verified": matched,
                "hash": target_hash,
            });
            let pretty = serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(pretty, structured));
        }

        if primary.is_empty() {
            return Err(ToolError::InvalidInput(
                "password input must not be empty".to_owned(),
            ));
        }

        let hash_str = match alg {
            "argon2id" => Argon2::default()
                .hash_password(primary.as_bytes())
                .map_err(|e| ToolError::Execution(format!("Argon2id hashing failed: {e}")))?
                .to_string(),
            "bcrypt" => bcrypt::hash(primary.as_str(), cost)
                .map_err(|e| ToolError::Execution(format!("Bcrypt hashing failed: {e}")))?,
            other => {
                return Err(ToolError::InvalidOption {
                    key: "algorithm".to_owned(),
                    reason: format!("unsupported password hash algorithm `{other}`"),
                });
            }
        };

        let structured = json!({
            "mode": "hash",
            "algorithm": alg,
            "hash": hash_str,
        });
        Ok(ToolOutput::with_structured(hash_str, structured))
    }
}
