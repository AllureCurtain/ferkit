//! OAuth 2.0 PKCE (`RFC 7636`) generator, challenge verifier & Auth URL builder (`oauth-pkce`).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use rand::Rng as _;
use serde_json::json;
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;
use url::Url;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

const UNRESERVED: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

/// Generates RFC 7636 PKCE verifier/challenge pairs, verifies an existing verifier against a
/// challenge, or builds a complete OAuth 2.0 / OIDC authorization URL.
pub struct OauthPkceTool;

impl Tool for OauthPkceTool {
    fn id(&self) -> &'static str {
        "oauth-pkce"
    }

    fn name(&self) -> &'static str {
        "OAuth 2.0 PKCE & Auth Builder"
    }

    fn summary(&self) -> &'static str {
        "Generate RFC 7636 PKCE verifier/S256 challenge, state & nonce, verify challenges, or build OAuth URLs"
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
        &["pkce", "oauth", "oidc-pkce"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "oauth",
            "oauth2",
            "pkce",
            "oidc",
            "rfc7636",
            "s256",
            "verifier",
            "challenge",
            "state",
            "nonce",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Generate fresh PKCE parameters, derive S256 from an input verifier, or verify a challenge",
                vec!["generate", "derive-from-input", "verify"],
                "generate",
            ),
            OptionSpec::int_opt(
                "length",
                "Verifier Length",
                "RFC 7636 code_verifier length (43–128 characters)",
                64,
                Some(43),
                Some(128),
            ),
            OptionSpec::text_opt(
                "challenge",
                "Expected Challenge",
                "Expected S256 code_challenge when verifying an input code_verifier",
                "",
            ),
            OptionSpec::text_opt(
                "auth_url",
                "Authorize Endpoint",
                "Optional OAuth 2.0 authorization endpoint URL (e.g. https://auth.example.com/authorize)",
                "",
            )
            .as_wide(),
            OptionSpec::text_opt(
                "client_id",
                "Client ID",
                "Optional OAuth client_id for building the authorization URL",
                "",
            ),
            OptionSpec::text_opt(
                "redirect_uri",
                "Redirect URI",
                "Optional OAuth redirect_uri callback URL",
                "",
            ),
            OptionSpec::text_opt(
                "scope",
                "Scope",
                "Space-delimited OAuth scopes (e.g. `openid profile email`)",
                "openid profile email",
            ),
        ]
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
        let mode = options.get_str("mode", "generate");
        let length = options.get_i64("length", 64).clamp(43, 128) as usize;
        let expected_challenge = options.get_str("challenge", "").trim();
        let auth_url_opt = options.get_str("auth_url", "").trim();
        let client_id = options.get_str("client_id", "").trim();
        let redirect_uri = options.get_str("redirect_uri", "").trim();
        let scope = options.get_str("scope", "openid profile email").trim();

        let raw_input = input.try_borrow_text()?;
        let trimmed_in = raw_input.trim();

        match mode {
            "generate" => {
                let verifier = random_unreserved(length);
                let challenge = s256_challenge(&verifier);
                let state = random_urlsafe(24);
                let nonce = random_urlsafe(24);
                let endpoint = if !auth_url_opt.is_empty() {
                    Some(auth_url_opt)
                } else if trimmed_in.starts_with("http://") || trimmed_in.starts_with("https://") {
                    Some(trimmed_in)
                } else {
                    None
                };

                let built_url = endpoint
                    .map(|ep| {
                        build_authorize_url(
                            ep,
                            if client_id.is_empty() {
                                "ferkit_client"
                            } else {
                                client_id
                            },
                            redirect_uri,
                            scope,
                            &state,
                            &nonce,
                            &challenge,
                        )
                    })
                    .transpose()?;

                let payload = json!({
                    "code_verifier": verifier,
                    "code_challenge": challenge,
                    "code_challenge_method": "S256",
                    "state": state,
                    "nonce": nonce,
                    "verifier_length": length,
                    "authorization_url": built_url,
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "derive-from-input" => {
                if trimmed_in.is_empty() {
                    return Err(ToolError::InvalidInput("input is empty".to_owned()));
                }
                validate_verifier(trimmed_in)?;
                let challenge = s256_challenge(trimmed_in);
                let payload = json!({
                    "code_verifier": trimmed_in,
                    "code_challenge": challenge,
                    "code_challenge_method": "S256",
                    "verifier_length": trimmed_in.len(),
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            "verify" => {
                if trimmed_in.is_empty() {
                    return Err(ToolError::InvalidInput("input is empty".to_owned()));
                }
                if expected_challenge.is_empty() {
                    return Err(ToolError::InvalidOption {
                        key: "challenge".to_owned(),
                        reason:
                            "provide `challenge` option to verify against the input code_verifier"
                                .to_owned(),
                    });
                }
                let computed = s256_challenge(trimmed_in);
                let valid = computed.len() == expected_challenge.len()
                    && bool::from(computed.as_bytes().ct_eq(expected_challenge.as_bytes()));
                let payload = json!({
                    "valid": valid,
                    "method": "S256",
                    "computed_challenge": computed,
                    "expected_challenge": expected_challenge,
                });
                let text = serde_json::to_string_pretty(&payload)
                    .map_err(|e| ToolError::Execution(e.to_string()))?;
                Ok(ToolOutput::with_structured(text, payload))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn validate_verifier(v: &str) -> ToolResult<()> {
    if !(43..=128).contains(&v.len()) {
        return Err(ToolError::InvalidInput(format!(
            "RFC 7636 code_verifier length must be 43–128 chars (got {})",
            v.len()
        )));
    }
    if !v.bytes().all(|b| UNRESERVED.contains(&b)) {
        return Err(ToolError::InvalidInput(
            "code_verifier contains non-RFC-7636 characters (allowed: A-Z a-z 0-9 - . _ ~)".into(),
        ));
    }
    Ok(())
}

fn s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn random_unreserved(len: usize) -> String {
    let mut rng = rand::rng();
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        let idx = rng.random_range(0..UNRESERVED.len());
        out.push(UNRESERVED[idx] as char);
    }
    out
}

fn random_urlsafe(bytes_len: usize) -> String {
    let mut rng = rand::rng();
    let mut buf = vec![0u8; bytes_len];
    rng.fill(&mut buf[..]);
    URL_SAFE_NO_PAD.encode(buf)
}

fn build_authorize_url(
    endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    scope: &str,
    state: &str,
    nonce: &str,
    challenge: &str,
) -> ToolResult<String> {
    let mut url = Url::parse(endpoint).map_err(|e| ToolError::InvalidOption {
        key: "mode".to_owned(),
        reason: format!("invalid authorize endpoint URL: {e}"),
    })?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code");
        q.append_pair("client_id", client_id);
        if !redirect_uri.is_empty() {
            q.append_pair("redirect_uri", redirect_uri);
        }
        if !scope.is_empty() {
            q.append_pair("scope", scope);
        }
        q.append_pair("state", state);
        q.append_pair("nonce", nonce);
        q.append_pair("code_challenge", challenge);
        q.append_pair("code_challenge_method", "S256");
    }
    Ok(url.into())
}
