//! Symmetric Authenticated & Block Encryption (`aes-gcm`):
//! - `aes-256-gcm` (AEAD, raw 256-bit hex key or salted Argon2id passphrase KDF)
//! - `chacha20-poly1305` (AEAD, raw 256-bit hex key or salted Argon2id passphrase KDF)
//! - `sm4-cbc` (GM/T 0002-2012 SM4-128 CBC + PKCS#7, raw 128-bit hex key or salted Argon2id KDF)

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm as Argon2Alg, Argon2, Params, Version};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use chacha20poly1305::ChaCha20Poly1305;
use rand::Rng;
use serde_json::json;
use sm4::Sm4;
use zeroize::Zeroizing;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};
use crate::tools::util::{decode_hex_clean, hex_bytes};

/// Self-describing 4-byte magic prefixes for salted Argon2id v2 passphrase envelopes:
/// - AES-256-GCM:       `FKT2 || 16B salt || 12B nonce || ciphertext || 16B tag`
/// - ChaCha20-Poly1305: `FKC2 || 16B salt || 12B nonce || ciphertext || 16B tag`
/// - SM4-128-CBC:       `FKS2 || 16B salt || 16B iv    || pkcs7-ciphertext`
const V2_MAGIC_AES: &[u8; 4] = b"FKT2";
const V2_MAGIC_CHACHA: &[u8; 4] = b"FKC2";
const V2_MAGIC_SM4: &[u8; 4] = b"FKS2";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;
const SM4_BLOCK_LEN: usize = 16;

/// Symmetric encryption & decryption supporting AES-256-GCM, ChaCha20-Poly1305, and SM4-CBC.
pub struct AesGcmTool;

impl Tool for AesGcmTool {
    fn id(&self) -> &'static str {
        "aes-gcm"
    }

    fn name(&self) -> &'static str {
        "Symmetric Cipher (AES / ChaCha20 / SM4)"
    }

    fn summary(&self) -> &'static str {
        "Encrypt & decrypt with AES-256-GCM, ChaCha20-Poly1305, or SM4-CBC (raw hex key or salted Argon2id passphrase)"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["aes", "aes256", "chacha20", "sm4", "encrypt", "decrypt"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "aes",
            "aes-256-gcm",
            "chacha20",
            "poly1305",
            "sm4",
            "gm",
            "gcm",
            "aead",
            "encrypt",
            "decrypt",
            "cipher",
            "argon2id",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Encrypt UTF-8 plaintext or decrypt a ciphertext envelope",
                vec!["encrypt", "decrypt"],
                "encrypt",
            ),
            OptionSpec::select_opt(
                "cipher",
                "Cipher",
                "Symmetric algorithm (`aes-256-gcm`, `chacha20-poly1305`, or `sm4-cbc`)",
                vec!["aes-256-gcm", "chacha20-poly1305", "sm4-cbc"],
                "aes-256-gcm",
            ),
            OptionSpec::text_opt(
                "key",
                "Key / Passphrase",
                "Raw hex key (64 hex for AES/ChaCha20, 32 hex for SM4) or passphrase (salted Argon2id)",
                "",
            )
            .as_secret()
            .as_wide(),
            OptionSpec::text_opt(
                "aad",
                "Associated Data (AAD)",
                "Optional authenticated associated data (AES-256-GCM / ChaCha20-Poly1305)",
                "",
            ),
            OptionSpec::select_opt(
                "encoding",
                "Envelope Encoding",
                "Binary encoding of the ciphertext envelope (`base64` or `hex`)",
                vec!["base64", "hex"],
                "base64",
            ),
        ]
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(
            ToolSample::single(concat!(
                "{\"merchant\":\"ferkit\",\"api_key\":\"",
                "rk_",
                "live_987654321\"}"
            ))
            .with_str_option("key", "ferkit-demo-passphrase"),
        )
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let mode = options.get_str("mode", "encrypt");
        let cipher_name = options.get_str("cipher", "aes-256-gcm");
        let key_raw = options.get_str("key", "");
        if key_raw.is_empty() {
            return Err(ToolError::InvalidOption {
                key: "key".to_owned(),
                reason: "encryption key or passphrase must not be empty".to_owned(),
            });
        }
        let aad = options.get_str("aad", "");
        let encoding = options.get_str("encoding", "base64");
        let raw_text = input.try_borrow_text()?;

        match cipher_name {
            "aes-256-gcm" => run_aead(
                &AeadRequest {
                    mode,
                    alg_label: "AES-256-GCM",
                    magic: V2_MAGIC_AES,
                    key_raw,
                    aad,
                    encoding,
                    raw_text: &raw_text,
                    allow_legacy_v1: true,
                },
                cancel,
                |k, nonce_raw, payload| {
                    let c = Aes256Gcm::new_from_slice(k).map_err(|e| {
                        ToolError::Execution(format!("AES-256 key init failed: {e}"))
                    })?;
                    let nonce = Nonce::try_from(&nonce_raw[..])
                        .map_err(|e| ToolError::Execution(format!("nonce init failed: {e}")))?;
                    c.encrypt(&nonce, payload).map_err(|_| {
                        ToolError::Execution("AES-256-GCM encryption failed".to_owned())
                    })
                },
                |k, nonce_raw, payload| {
                    let c = Aes256Gcm::new_from_slice(k).map_err(|e| {
                        ToolError::Execution(format!("AES-256 key init failed: {e}"))
                    })?;
                    let nonce = Nonce::try_from(&nonce_raw[..]).map_err(|e| {
                        ToolError::InvalidInput(format!("invalid 12-byte nonce: {e}"))
                    })?;
                    c.decrypt(&nonce, payload).map_err(|_| {
                        ToolError::InvalidInput(
                            "AES-256-GCM authentication tag mismatch (wrong key, wrong AAD, or tampered ciphertext)"
                                .to_owned(),
                        )
                    })
                },
            ),
            "chacha20-poly1305" => run_aead(
                &AeadRequest {
                    mode,
                    alg_label: "ChaCha20-Poly1305",
                    magic: V2_MAGIC_CHACHA,
                    key_raw,
                    aad,
                    encoding,
                    raw_text: &raw_text,
                    allow_legacy_v1: false,
                },
                cancel,
                |k, nonce_raw, payload| {
                    let c = ChaCha20Poly1305::new_from_slice(k).map_err(|e| {
                        ToolError::Execution(format!("ChaCha20 key init failed: {e}"))
                    })?;
                    let ch_nonce = chacha20poly1305::Nonce::try_from(&nonce_raw[..])
                        .map_err(|e| ToolError::Execution(format!("nonce init failed: {e}")))?;
                    c.encrypt(&ch_nonce, payload).map_err(|_| {
                        ToolError::Execution("ChaCha20-Poly1305 encryption failed".to_owned())
                    })
                },
                |k, nonce_raw, payload| {
                    let c = ChaCha20Poly1305::new_from_slice(k).map_err(|e| {
                        ToolError::Execution(format!("ChaCha20 key init failed: {e}"))
                    })?;
                    let ch_nonce =
                        chacha20poly1305::Nonce::try_from(&nonce_raw[..]).map_err(|e| {
                            ToolError::InvalidInput(format!("invalid 12-byte nonce: {e}"))
                        })?;
                    c.decrypt(&ch_nonce, payload).map_err(|_| {
                        ToolError::InvalidInput(
                            "ChaCha20-Poly1305 authentication tag mismatch (wrong key, wrong AAD, or tampered ciphertext)"
                                .to_owned(),
                        )
                    })
                },
            ),
            "sm4-cbc" => run_sm4_cbc(mode, key_raw, aad, encoding, &raw_text, cancel),
            other => Err(ToolError::InvalidOption {
                key: "cipher".to_owned(),
                reason: format!("unsupported cipher `{other}`"),
            }),
        }
    }
}

struct AeadRequest<'a> {
    mode: &'a str,
    alg_label: &'static str,
    magic: &'a [u8; 4],
    key_raw: &'a str,
    aad: &'a str,
    encoding: &'a str,
    raw_text: &'a str,
    allow_legacy_v1: bool,
}

fn run_aead(
    req: &AeadRequest<'_>,
    cancel: &CancellationToken,
    encrypt_fn: impl Fn(&[u8; 32], &[u8; NONCE_LEN], Payload<'_, '_>) -> ToolResult<Vec<u8>>,
    decrypt_fn: impl Fn(&[u8; 32], &[u8; NONCE_LEN], Payload<'_, '_>) -> ToolResult<Vec<u8>>,
) -> ToolResult<ToolOutput> {
    let raw_hex_key = try_parse_raw_hex_key::<32>(req.key_raw);

    match req.mode {
        "encrypt" => {
            let mut nonce_raw = [0u8; NONCE_LEN];
            rand::rng().fill(&mut nonce_raw);

            let (key_bytes, kdf_mode, salt_opt): (
                Zeroizing<[u8; 32]>,
                &'static str,
                Option<[u8; SALT_LEN]>,
            ) = if let Some(raw_key) = raw_hex_key {
                (raw_key, "raw-256bit-hex", None)
            } else {
                let mut salt = [0u8; SALT_LEN];
                rand::rng().fill(&mut salt);
                let derived = derive_argon2id_key(req.key_raw.as_bytes(), &salt)?;
                (derived, "argon2id-salted-v2", Some(salt))
            };

            cancel.check()?;
            let ciphertext = encrypt_fn(
                &key_bytes,
                &nonce_raw,
                Payload {
                    msg: req.raw_text.as_bytes(),
                    aad: req.aad.as_bytes(),
                },
            )?;

            let mut combined = Vec::with_capacity(
                salt_opt.map_or(0, |_| req.magic.len() + SALT_LEN) + NONCE_LEN + ciphertext.len(),
            );
            if let Some(salt) = salt_opt {
                combined.extend_from_slice(req.magic);
                combined.extend_from_slice(&salt);
            }
            combined.extend_from_slice(&nonce_raw);
            combined.extend_from_slice(&ciphertext);

            let encoded = encode_binary_envelope(&combined, req.encoding)?;
            let tag_start = ciphertext.len().saturating_sub(TAG_LEN);
            let structured = json!({
                "mode": "encrypt",
                "algorithm": req.alg_label,
                "authenticated": true,
                "key_mode": kdf_mode,
                "salt_hex": salt_opt.map(|s| hex_bytes(&s)),
                "nonce_hex": hex_bytes(&nonce_raw),
                "tag_hex": hex_bytes(&ciphertext[tag_start..]),
                "aad_bytes": req.aad.len(),
                "envelope": encoded,
            });
            Ok(ToolOutput::with_structured(encoded, structured))
        }
        "decrypt" => {
            let trimmed = req.raw_text.trim();
            let combined = decode_binary_envelope(trimmed, req.encoding)?;

            let (key_bytes, kdf_mode, nonce_slice, ct_and_tag) = if raw_hex_key.is_none()
                && combined.starts_with(req.magic)
                && combined.len() >= req.magic.len() + SALT_LEN + NONCE_LEN + TAG_LEN
            {
                let salt = &combined[req.magic.len()..req.magic.len() + SALT_LEN];
                let rest = &combined[req.magic.len() + SALT_LEN..];
                let (nonce_slice, ct_and_tag) = rest.split_at(NONCE_LEN);
                let derived = derive_argon2id_key(req.key_raw.as_bytes(), salt)?;
                (derived, "argon2id-salted-v2", nonce_slice, ct_and_tag)
            } else {
                if combined.len() < NONCE_LEN + TAG_LEN {
                    return Err(ToolError::InvalidInput(format!(
                        "{} envelope too short ({} bytes; expected >= 28 bytes for 12B nonce + 16B tag)",
                        req.alg_label,
                        combined.len()
                    )));
                }
                let (nonce_slice, ct_and_tag) = combined.split_at(NONCE_LEN);
                if let Some(raw_key) = raw_hex_key {
                    (raw_key, "raw-256bit-hex", nonce_slice, ct_and_tag)
                } else if req.allow_legacy_v1 {
                    let legacy = Zeroizing::new(blake3::derive_key(
                        "ferkit-aes-256-gcm-v1",
                        req.key_raw.as_bytes(),
                    ));
                    (legacy, "blake3-legacy-v1", nonce_slice, ct_and_tag)
                } else {
                    return Err(ToolError::InvalidInput(format!(
                        "missing `{}` passphrase envelope header (or pass a 64-char hex raw 256-bit key)",
                        std::str::from_utf8(req.magic).unwrap_or("v2")
                    )));
                }
            };

            cancel.check()?;
            let nonce_arr: [u8; NONCE_LEN] = nonce_slice
                .try_into()
                .map_err(|_| ToolError::InvalidInput("invalid 12-byte nonce".to_owned()))?;
            let plaintext_bytes = Zeroizing::new(decrypt_fn(
                &key_bytes,
                &nonce_arr,
                Payload {
                    msg: ct_and_tag,
                    aad: req.aad.as_bytes(),
                },
            )?);
            let plaintext = String::from_utf8(plaintext_bytes.to_vec()).map_err(|e| {
                ToolError::Execution(format!("decrypted payload is not valid UTF-8: {e}"))
            })?;

            let structured = json!({
                "mode": "decrypt",
                "algorithm": req.alg_label,
                "authenticated": true,
                "key_mode": kdf_mode,
                "nonce_hex": hex_bytes(nonce_slice),
                "plaintext": plaintext,
            });
            Ok(ToolOutput::with_structured(plaintext, structured))
        }
        other => Err(ToolError::InvalidOption {
            key: "mode".to_owned(),
            reason: format!("unsupported mode `{other}`"),
        }),
    }
}

fn run_sm4_cbc(
    mode: &str,
    key_raw: &str,
    aad: &str,
    encoding: &str,
    raw_text: &str,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    if !aad.is_empty() {
        return Err(ToolError::InvalidOption {
            key: "aad".to_owned(),
            reason: "SM4-CBC is unauthenticated and does not support AAD; use `aes-256-gcm` or `chacha20-poly1305` for authenticated encryption with AAD".to_owned(),
        });
    }

    let raw_hex_key = try_parse_raw_hex_key::<16>(key_raw);

    match mode {
        "encrypt" => {
            let mut iv = [0u8; SM4_BLOCK_LEN];
            rand::rng().fill(&mut iv);

            let (key16, kdf_mode, salt_opt): (
                Zeroizing<[u8; 16]>,
                &'static str,
                Option<[u8; SALT_LEN]>,
            ) = if let Some(k) = raw_hex_key {
                (k, "raw-128bit-hex", None)
            } else {
                let mut salt = [0u8; SALT_LEN];
                rand::rng().fill(&mut salt);
                let derived = derive_argon2id_key(key_raw.as_bytes(), &salt)?;
                let mut k16 = Zeroizing::new([0u8; 16]);
                k16.copy_from_slice(&derived[..16]);
                (k16, "argon2id-salted-v2", Some(salt))
            };

            cancel.check()?;
            let encryptor = cbc::Encryptor::<Sm4>::new_from_slices(key16.as_slice(), &iv)
                .map_err(|e| ToolError::Execution(format!("SM4-CBC key init failed: {e}")))?;
            let ciphertext = encryptor.encrypt_padded_vec::<Pkcs7>(raw_text.as_bytes());

            let mut combined = Vec::with_capacity(
                salt_opt.map_or(0, |_| V2_MAGIC_SM4.len() + SALT_LEN)
                    + SM4_BLOCK_LEN
                    + ciphertext.len(),
            );
            if let Some(salt) = salt_opt {
                combined.extend_from_slice(V2_MAGIC_SM4);
                combined.extend_from_slice(&salt);
            }
            combined.extend_from_slice(&iv);
            combined.extend_from_slice(&ciphertext);

            let encoded = encode_binary_envelope(&combined, encoding)?;
            let structured = json!({
                "mode": "encrypt",
                "algorithm": "SM4-128-CBC",
                "authenticated": false,
                "key_mode": kdf_mode,
                "salt_hex": salt_opt.map(|s| hex_bytes(&s)),
                "iv_hex": hex_bytes(&iv),
                "envelope": encoded,
            });
            Ok(ToolOutput::with_structured(encoded, structured))
        }
        "decrypt" => {
            const UNIFORM_DECRYPT_ERR: &str =
                "SM4-CBC decryption failed (wrong key or corrupted ciphertext)";

            let trimmed = raw_text.trim();
            let combined = decode_binary_envelope(trimmed, encoding)?;

            let (key16, kdf_mode, iv, ct) = if raw_hex_key.is_none()
                && combined.starts_with(V2_MAGIC_SM4)
                && combined.len() >= V2_MAGIC_SM4.len() + SALT_LEN + SM4_BLOCK_LEN * 2
            {
                let salt = &combined[V2_MAGIC_SM4.len()..V2_MAGIC_SM4.len() + SALT_LEN];
                let rest = &combined[V2_MAGIC_SM4.len() + SALT_LEN..];
                let (iv, ct) = rest.split_at(SM4_BLOCK_LEN);
                let derived = derive_argon2id_key(key_raw.as_bytes(), salt)?;
                let mut k16 = Zeroizing::new([0u8; 16]);
                k16.copy_from_slice(&derived[..16]);
                (k16, "argon2id-salted-v2", iv, ct)
            } else if let Some(k) = raw_hex_key {
                if combined.len() < SM4_BLOCK_LEN * 2 {
                    return Err(ToolError::InvalidInput(UNIFORM_DECRYPT_ERR.to_owned()));
                }
                let (iv, ct) = combined.split_at(SM4_BLOCK_LEN);
                (k, "raw-128bit-hex", iv, ct)
            } else {
                return Err(ToolError::InvalidInput(
                    "missing `FKS2` SM4 passphrase envelope header (or pass a 32-char hex 128-bit key)"
                        .to_owned(),
                ));
            };

            if ct.is_empty() || !ct.len().is_multiple_of(SM4_BLOCK_LEN) {
                return Err(ToolError::InvalidInput(UNIFORM_DECRYPT_ERR.to_owned()));
            }

            cancel.check()?;
            let decryptor = cbc::Decryptor::<Sm4>::new_from_slices(key16.as_slice(), iv)
                .map_err(|_| ToolError::InvalidInput(UNIFORM_DECRYPT_ERR.to_owned()))?;
            let plaintext_bytes = Zeroizing::new(
                decryptor
                    .decrypt_padded_vec::<Pkcs7>(ct)
                    .map_err(|_| ToolError::InvalidInput(UNIFORM_DECRYPT_ERR.to_owned()))?,
            );
            let plaintext = String::from_utf8(plaintext_bytes.to_vec())
                .map_err(|_| ToolError::InvalidInput(UNIFORM_DECRYPT_ERR.to_owned()))?;

            let structured = json!({
                "mode": "decrypt",
                "algorithm": "SM4-128-CBC",
                "authenticated": false,
                "key_mode": kdf_mode,
                "iv_hex": hex_bytes(iv),
                "plaintext": plaintext,
            });
            Ok(ToolOutput::with_structured(plaintext, structured))
        }
        other => Err(ToolError::InvalidOption {
            key: "mode".to_owned(),
            reason: format!("unsupported mode `{other}`"),
        }),
    }
}

fn try_parse_raw_hex_key<const N: usize>(raw: &str) -> Option<Zeroizing<[u8; N]>> {
    let trimmed = raw.trim();
    if trimmed.len() == N * 2 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        if let Ok(bytes) = hex::decode(trimmed).map(Zeroizing::new) {
            if let Ok(arr) = <[u8; N]>::try_from(bytes.as_slice()) {
                return Some(Zeroizing::new(arr));
            }
        }
    }
    None
}

fn derive_argon2id_key(passphrase: &[u8], salt: &[u8]) -> ToolResult<Zeroizing<[u8; 32]>> {
    // OWASP interactive profile: 19 MiB memory, 2 iterations, 1 lane.
    let params = Params::new(19 * 1024, 2, 1, Some(32))
        .map_err(|e| ToolError::Execution(format!("Argon2id params error: {e}")))?;
    let argon2 = Argon2::new(Argon2Alg::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(passphrase, salt, out.as_mut())
        .map_err(|e| ToolError::Execution(format!("Argon2id key derivation failed: {e}")))?;
    Ok(out)
}

fn encode_binary_envelope(combined: &[u8], encoding: &str) -> ToolResult<String> {
    match encoding {
        "base64" => Ok(STANDARD.encode(combined)),
        "hex" => Ok(hex_bytes(combined)),
        other => Err(ToolError::InvalidOption {
            key: "encoding".to_owned(),
            reason: format!("unsupported encoding `{other}`"),
        }),
    }
}

fn decode_binary_envelope(raw: &str, encoding: &str) -> ToolResult<Vec<u8>> {
    match encoding {
        "hex" => decode_hex_clean(raw),
        "base64" => STANDARD
            .decode(raw)
            .or_else(|_| URL_SAFE_NO_PAD.decode(raw.trim_end_matches('=')))
            .map_err(|e| ToolError::InvalidInput(format!("invalid base64 ciphertext: {e}"))),
        other => Err(ToolError::InvalidOption {
            key: "encoding".to_owned(),
            reason: format!("unsupported encoding `{other}`"),
        }),
    }
}
