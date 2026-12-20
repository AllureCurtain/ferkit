//! Asymmetric Key Pair & SSH Key Generator (`keygen`):
//! Generates Ed25519, ECDSA P-256, ECDSA P-384, RSA-2048, or RSA-3072 key pairs
//! with PKCS#8 Private PEM, SPKI Public PEM, OpenSSH public key line, and SHA-256 fingerprint.

use std::convert::Infallible;

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use base64::Engine;
use ed25519_dalek::rand_core::{TryCryptoRng, TryRng};
use ed25519_dalek::SigningKey;
use pkcs8::{EncodePrivateKey, LineEnding};
use rand::Rng;
use rsa::traits::PublicKeyParts;
use rsa::{Generate, PrivateKey};
use serde_json::json;
use sha2::{Digest, Sha256};
use spki::EncodePublicKey;

/// Bridges workspace `rand` (`ThreadRng`) into the `rand_core 0.10` traits used by RustCrypto 0.14 / RSA 0.10 / Ed25519 3.0.
struct CsprngBridge;

impl TryRng for CsprngBridge {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(rand::rng().random())
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(rand::rng().random())
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        rand::rng().fill(dst);
        Ok(())
    }
}

impl TryCryptoRng for CsprngBridge {}

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

/// Generates offline asymmetric cryptographic key pairs (Ed25519, ECDSA P-256/P-384, RSA-2048/3072).
pub struct KeygenTool;

impl Tool for KeygenTool {
    fn id(&self) -> &'static str {
        "keygen"
    }

    fn name(&self) -> &'static str {
        "Key Pair & SSH Key Generator"
    }

    fn summary(&self) -> &'static str {
        "Generate Ed25519, ECDSA P-256/P-384, or RSA-2048/3072 key pairs (PEM + OpenSSH + SHA-256 fingerprint)"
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
        &[
            "ssh-keygen",
            "rsa-keygen",
            "ed25519",
            "ecdsa-keygen",
            "keypair",
        ]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "keygen", "ssh", "ed25519", "ecdsa", "p256", "p384", "rsa", "pem", "pkcs8", "spki",
            "keypair",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "algorithm",
                "Algorithm",
                "Asymmetric key algorithm",
                vec![
                    "ed25519",
                    "ecdsa-p256",
                    "ecdsa-p384",
                    "rsa-2048",
                    "rsa-3072",
                ],
                "ed25519",
            ),
            OptionSpec::text_opt(
                "comment",
                "SSH Comment",
                "Optional comment appended to OpenSSH public key line",
                "ferkit@local",
            ),
            OptionSpec::select_opt(
                "output",
                "Output Format",
                "Render human-readable PEM + SSH bundle or JSON",
                vec!["bundle", "public-only", "json"],
                "bundle",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("output", "bundle") {
            "json" => (None, Some("json")),
            _ => (None, None),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("output", "bundle") {
            "json" => "json",
            _ => "pem",
        }
    }

    fn execute(
        &self,
        _input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let algorithm = options.get_str("algorithm", "ed25519");
        let comment = options.get_str("comment", "ferkit@local").trim();
        let output_fmt = options.get_str("output", "bundle");

        let mut rng = CsprngBridge;
        let (priv_pem, pub_pem, openssh_pub, fingerprint) = match algorithm {
            "ed25519" => {
                let sk = SigningKey::generate(&mut rng);
                let vk = sk.verifying_key();
                let priv_pem = sk
                    .to_pkcs8_pem(LineEnding::LF)
                    .map_err(|e| {
                        ToolError::Execution(format!("Ed25519 PKCS#8 encode failed: {e}"))
                    })?
                    .to_string();
                let pub_pem = vk.to_public_key_pem(LineEnding::LF).map_err(|e| {
                    ToolError::Execution(format!("Ed25519 SPKI encode failed: {e}"))
                })?;
                let blob = openssh_ed25519_blob(vk.as_bytes());
                let fp = openssh_sha256_fp(&blob);
                let ssh = format_openssh("ssh-ed25519", &blob, comment);
                (priv_pem, pub_pem, ssh, fp)
            }
            "ecdsa-p256" => {
                let sk = p256::SecretKey::generate_from_rng(&mut rng);
                let pk = sk.public_key();
                let priv_pem = sk
                    .to_pkcs8_pem(LineEnding::LF)
                    .map_err(|e| ToolError::Execution(format!("P-256 PKCS#8 encode failed: {e}")))?
                    .to_string();
                let pub_pem = pk
                    .to_public_key_pem(LineEnding::LF)
                    .map_err(|e| ToolError::Execution(format!("P-256 SPKI encode failed: {e}")))?;
                let sec1 = pk.to_sec1_bytes();
                let blob = openssh_ecdsa_blob("ecdsa-sha2-nistp256", "nistp256", &sec1);
                let fp = openssh_sha256_fp(&blob);
                let ssh = format_openssh("ecdsa-sha2-nistp256", &blob, comment);
                (priv_pem, pub_pem, ssh, fp)
            }
            "ecdsa-p384" => {
                let sk = p384::SecretKey::generate_from_rng(&mut rng);
                let pk = sk.public_key();
                let priv_pem = sk
                    .to_pkcs8_pem(LineEnding::LF)
                    .map_err(|e| ToolError::Execution(format!("P-384 PKCS#8 encode failed: {e}")))?
                    .to_string();
                let pub_pem = pk
                    .to_public_key_pem(LineEnding::LF)
                    .map_err(|e| ToolError::Execution(format!("P-384 SPKI encode failed: {e}")))?;
                let sec1 = pk.to_sec1_bytes();
                let blob = openssh_ecdsa_blob("ecdsa-sha2-nistp384", "nistp384", &sec1);
                let fp = openssh_sha256_fp(&blob);
                let ssh = format_openssh("ecdsa-sha2-nistp384", &blob, comment);
                (priv_pem, pub_pem, ssh, fp)
            }
            "rsa-2048" | "rsa-3072" => {
                let bits = if algorithm == "rsa-3072" { 3072 } else { 2048 };
                let sk = PrivateKey::new(&mut rng, bits)
                    .map_err(|e| ToolError::Execution(format!("RSA-{bits} keygen failed: {e}")))?;
                cancel.check()?;
                let pk = sk.to_public_key();
                let priv_pem = sk
                    .to_pkcs8_pem(LineEnding::LF)
                    .map_err(|e| ToolError::Execution(format!("RSA PKCS#8 encode failed: {e}")))?
                    .to_string();
                let pub_pem = pk
                    .to_public_key_pem(LineEnding::LF)
                    .map_err(|e| ToolError::Execution(format!("RSA SPKI encode failed: {e}")))?;
                let blob = openssh_rsa_blob(&pk.e_bytes(), &pk.n_bytes());
                let fp = openssh_sha256_fp(&blob);
                let ssh = format_openssh("ssh-rsa", &blob, comment);
                (priv_pem, pub_pem, ssh, fp)
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "algorithm".to_owned(),
                    reason: format!("unsupported algorithm `{other}`"),
                });
            }
        };

        let structured = json!({
            "algorithm": algorithm,
            "ssh_fingerprint": fingerprint,
            "openssh_public_key": openssh_pub,
            "public_key_pem": pub_pem.trim_end(),
            "private_key_pem": priv_pem.trim_end(),
        });

        let text = match output_fmt {
            "json" => serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?,
            "public-only" => format!(
                "# Algorithm: {algorithm}\n# Fingerprint: {fingerprint}\n\n{openssh_pub}\n\n{}",
                pub_pem.trim_end()
            ),
            "bundle" => format!(
                "# Algorithm: {algorithm}\n# SSH Fingerprint: {fingerprint}\n\n=== OpenSSH Public Key ===\n{openssh_pub}\n\n=== Public Key (SPKI PEM) ===\n{}\n\n=== Private Key (PKCS#8 PEM) ===\n{}",
                pub_pem.trim_end(),
                priv_pem.trim_end()
            ),
            other => {
                return Err(ToolError::InvalidOption {
                    key: "output".to_owned(),
                    reason: format!("unsupported output `{other}`"),
                });
            }
        };

        Ok(ToolOutput::with_structured(text, structured))
    }
}

fn push_ssh_bytes(buf: &mut Vec<u8>, data: &[u8]) {
    let len = data.len() as u32;
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(data);
}

fn push_ssh_mpint(buf: &mut Vec<u8>, be_bytes: &[u8]) {
    let trimmed = match be_bytes.iter().position(|&b| b != 0) {
        Some(pos) => &be_bytes[pos..],
        None => &[],
    };
    if trimmed.is_empty() {
        buf.extend_from_slice(&0u32.to_be_bytes());
    } else if trimmed[0] & 0x80 != 0 {
        let len = (trimmed.len() + 1) as u32;
        buf.extend_from_slice(&len.to_be_bytes());
        buf.push(0x00);
        buf.extend_from_slice(trimmed);
    } else {
        push_ssh_bytes(buf, trimmed);
    }
}

fn openssh_ed25519_blob(pk_bytes: &[u8; 32]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(64);
    push_ssh_bytes(&mut blob, b"ssh-ed25519");
    push_ssh_bytes(&mut blob, pk_bytes);
    blob
}

fn openssh_ecdsa_blob(key_type: &str, curve_id: &str, sec1_point: &[u8]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(128);
    push_ssh_bytes(&mut blob, key_type.as_bytes());
    push_ssh_bytes(&mut blob, curve_id.as_bytes());
    push_ssh_bytes(&mut blob, sec1_point);
    blob
}

fn openssh_rsa_blob(e_bytes: &[u8], n_bytes: &[u8]) -> Vec<u8> {
    let mut blob = Vec::with_capacity(e_bytes.len() + n_bytes.len() + 32);
    push_ssh_bytes(&mut blob, b"ssh-rsa");
    push_ssh_mpint(&mut blob, e_bytes);
    push_ssh_mpint(&mut blob, n_bytes);
    blob
}

fn openssh_sha256_fp(blob: &[u8]) -> String {
    let digest = Sha256::digest(blob);
    format!("SHA256:{}", STANDARD_NO_PAD.encode(digest))
}

fn format_openssh(key_type: &str, blob: &[u8], comment: &str) -> String {
    let encoded = STANDARD.encode(blob);
    if comment.is_empty() {
        format!("{key_type} {encoded}")
    } else {
        format!("{key_type} {encoded} {comment}")
    }
}
