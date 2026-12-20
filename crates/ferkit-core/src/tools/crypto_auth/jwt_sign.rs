//! JWT Generator & Signer (`jwt-sign`).

use std::str::FromStr;

use chrono::Utc;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Generates and signs JWT tokens locally across HMAC, RSA, RSA-PSS, ECDSA, and EdDSA.
pub struct JwtSignTool;

impl Tool for JwtSignTool {
    fn id(&self) -> &'static str {
        "jwt-sign"
    }

    fn name(&self) -> &'static str {
        "JWT Generator & Signer"
    }

    fn summary(&self) -> &'static str {
        "Generate and sign JWT tokens (HS*/RS*/PS*/ES*/EdDSA) from JSON claims"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["jwt-encode", "jwt-gen"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "jwt", "sign", "encode", "token", "bearer", "hs256", "rs256", "ps256", "es256",
            "eddsa", "auth",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "algorithm",
                "Algorithm",
                "JWT signing algorithm",
                vec![
                    "HS256", "HS384", "HS512", "RS256", "RS384", "RS512", "PS256", "PS384",
                    "PS512", "ES256", "ES384", "EdDSA",
                ],
                "HS256",
            ),
            OptionSpec::text_opt(
                "secret",
                "Secret or Private Key PEM",
                "HMAC secret (for HS*) or PKCS#8 PEM private key (for RS*/PS*/ES*/EdDSA)",
                "",
            )
            .as_secret()
            .as_wide(),
            OptionSpec::int_opt(
                "expires_in_secs",
                "Expires In (s)",
                "Auto-populate `iat` and `exp = iat + N` when missing (`0` disables auto `exp`)",
                3600,
                Some(0),
                Some(315_360_000),
            ),
            OptionSpec::text_opt(
                "kid",
                "Key ID (kid).as_compact()",
                "Optional JWT header `kid` value",
                "",
            ),
        ]
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(
            ToolSample::single(
                "{\n  \"sub\": \"usr_ferkit_01\",\n  \"email\": \"dev@ferkit.dev\",\n  \"roles\": [\"admin\", \"billing\"]\n}",
            )
            .with_str_option("secret", "ferkit-demo-jwt-secret-256"),
        )
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (Some("json"), None)
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let _ = jsonwebtoken::crypto::rust_crypto::DEFAULT_PROVIDER.install_default();

        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        let mut claims: Value = if trimmed.is_empty() {
            json!({
                "sub": "usr_ferkit_01",
                "name": "FerKit Developer",
                "role": "admin"
            })
        } else {
            serde_json::from_str(trimmed).map_err(|e| {
                ToolError::InvalidInput(format!("JWT claims must be valid JSON: {e}"))
            })?
        };

        let Some(obj) = claims.as_object_mut() else {
            return Err(ToolError::InvalidInput(
                "JWT claims payload must be a JSON object (`{ ... }`)".to_owned(),
            ));
        };

        let now = Utc::now().timestamp();
        let ttl = options.get_i64("expires_in_secs", 3600).max(0);
        if ttl > 0 {
            obj.entry("iat".to_owned()).or_insert_with(|| json!(now));
            obj.entry("exp".to_owned())
                .or_insert_with(|| json!(now + ttl));
        }

        let alg_str = options.get_str("algorithm", "HS256");
        let alg = Algorithm::from_str(alg_str).map_err(|_| ToolError::InvalidOption {
            key: "algorithm".to_owned(),
            reason: format!("unsupported JWT algorithm `{alg_str}`"),
        })?;

        let secret = options.get_str("secret", "");
        if secret.is_empty() {
            return Err(ToolError::InvalidOption {
                key: "secret".to_owned(),
                reason: "signing secret or PEM private key must not be empty".to_owned(),
            });
        }

        let normalized_pem = Zeroizing::new(secret.replace("\\n", "\n"));
        let secret_bytes = Zeroizing::new(secret.as_bytes().to_vec());
        let encoding_key = match alg {
            Algorithm::HS256 | Algorithm::HS384 | Algorithm::HS512 => {
                EncodingKey::from_secret(&secret_bytes).map_err(|e| ToolError::InvalidOption {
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
                EncodingKey::from_rsa_pem(normalized_pem.as_bytes()).map_err(|e| {
                    ToolError::InvalidOption {
                        key: "secret".to_owned(),
                        reason: format!("invalid RSA private key PEM: {e}"),
                    }
                })?
            }
            Algorithm::ES256 | Algorithm::ES384 => {
                EncodingKey::from_ec_pem(normalized_pem.as_bytes()).map_err(|e| {
                    ToolError::InvalidOption {
                        key: "secret".to_owned(),
                        reason: format!("invalid EC PKCS#8 private key PEM: {e}"),
                    }
                })?
            }
            Algorithm::EdDSA => {
                EncodingKey::from_ed_pem(normalized_pem.as_bytes()).map_err(|e| {
                    ToolError::InvalidOption {
                        key: "secret".to_owned(),
                        reason: format!("invalid Ed25519 PKCS#8 private key PEM: {e}"),
                    }
                })?
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "algorithm".to_owned(),
                    reason: format!("unsupported JWT algorithm `{other:?}`"),
                });
            }
        };

        let mut header = Header::new(alg);
        let kid = options.get_str("kid", "").trim();
        if !kid.is_empty() {
            header.kid = Some(kid.to_owned());
        }

        let token = jsonwebtoken::encode(&header, &claims, &encoding_key)
            .map_err(|e| ToolError::Execution(format!("JWT signing failed: {e}")))?;

        let structured = json!({
            "token": token,
            "algorithm": alg_str,
            "header": {
                "alg": alg_str,
                "typ": "JWT",
                "kid": header.kid,
            },
            "claims": claims,
        });
        Ok(ToolOutput::with_structured(token, structured))
    }
}
