//! Reversible Privacy Airlock: deterministic, format-preserving secret/PII sealing with
//! `zeroize`-backed in-memory storage and AES-256-GCM encrypted vault persistence.

#![cfg(feature = "crypto-auth")]

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use pbkdf2::pbkdf2_hmac;
use rand::Rng;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::tools::crypto_auth::secret_scan::{mask_preview, scan_secret_spans};

const VAULT_VERSION: u32 = 1;
const VAULT_ALG: &str = "aes-256-gcm";
const VAULT_KDF: &str = "pbkdf2-hmac-sha256";
const PBKDF2_ITERATIONS: u32 = 200_000;
const NONCE_LEN: usize = 12;
const SALT_LEN: usize = 16;

/// Configuration flags controlling what categories [`AirlockVault::seal_text`] seals.
#[derive(Debug, Clone, Default)]
pub struct AirlockOptions {
    /// Also seal common PII patterns (emails, IPv4 addresses, phone numbers, Luhn credit cards).
    pub include_pii: bool,
    /// Also seal `.env`-style secret key values (e.g. `API_TOKEN=...`, `CLIENT_SECRET=...`).
    pub include_dotenv_keys: bool,
}

/// Safe, non-sensitive metadata describing a sealed secret token (never contains raw values).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AirlockReplacementMeta {
    /// Deterministic placeholder token substituted into sealed text (e.g. `__FK_AWS_KEY_01__`).
    pub token: String,
    /// Detection rule identifier that matched this secret.
    pub rule_id: String,
    /// Human-readable label for the matched secret kind.
    pub label: String,
    /// Severity tier reported by the matching rule (e.g. `HIGH`, `MEDIUM`, `LOW`).
    pub severity: String,
    /// Number of occurrences of this secret replaced in the operation or vault.
    pub count: usize,
    /// Redacted preview of the original secret safe for display and logging.
    pub masked_preview: String,
}

/// Result returned by [`AirlockVault::seal_text`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SealReport {
    /// Input text with detected secrets replaced by deterministic vault tokens.
    pub sealed_text: String,
    /// Total number of secret occurrences replaced in this call.
    pub total_replacements: usize,
    /// Number of distinct secrets replaced in this call.
    pub unique_secrets: usize,
    /// Non-sensitive metadata for each distinct secret replaced in this call.
    pub replacements: Vec<AirlockReplacementMeta>,
}

/// Result returned by [`AirlockVault::unseal_text`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UnsealReport {
    /// Text with all known vault tokens restored to their original secret values.
    pub unsealed_text: String,
    /// Total number of token occurrences successfully restored.
    pub restored_count: usize,
    /// Distinct `__FK_*__` tokens found in the input that are absent from this vault.
    pub unresolved_tokens: Vec<String>,
}

struct VaultEntry {
    token: String,
    raw_value: Zeroizing<String>,
    rule_id: String,
    label: String,
    severity: String,
    masked_preview: String,
    count: usize,
}

#[derive(Serialize, Deserialize)]
struct SerializedEntry {
    token: String,
    raw_value: String,
    rule_id: String,
    label: String,
    severity: String,
    masked_preview: String,
    count: usize,
}

#[derive(Serialize, Deserialize)]
struct SerializedVaultPayload {
    entries: Vec<SerializedEntry>,
    kind_counters: HashMap<String, usize>,
}

#[derive(Serialize, Deserialize)]
struct KeyEncryptedEnvelope {
    version: u32,
    alg: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

#[derive(Serialize, Deserialize)]
struct PassphraseEncryptedEnvelope {
    version: u32,
    alg: String,
    kdf: String,
    salt_b64: String,
    nonce_b64: String,
    ciphertext_b64: String,
}

/// Local, offline reversible secret vault storing deterministic `__FK_<KIND>_<NN>__` mappings.
///
/// Raw secrets are held inside `zeroize::Zeroizing<String>` and are never exposed via `Debug`
/// or [`AirlockVault::metadata`].
#[derive(Default)]
pub struct AirlockVault {
    entries: Vec<VaultEntry>,
    token_to_index: HashMap<String, usize>,
    kind_counters: HashMap<String, usize>,
}

impl fmt::Debug for AirlockVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tokens: Vec<&str> = self.entries.iter().map(|e| e.token.as_str()).collect();
        f.debug_struct("AirlockVault")
            .field("unique_secrets", &self.entries.len())
            .field("tokens", &tokens)
            .finish()
    }
}

#[derive(Clone, Debug)]
struct CandidateSpan {
    start: usize,
    end: usize,
    priority: u8,
    rule_id: &'static str,
    label: &'static str,
    severity: &'static str,
}

impl AirlockVault {
    /// Creates an empty vault.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of unique sealed secrets stored in this vault.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no secrets have been sealed yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Deterministically seals detected secrets (and optional `.env` secret values / PII) in
    /// `input`, reusing existing tokens when the exact same secret was previously sealed in this
    /// vault.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::Cancelled`] if `cancel` is triggered before or during scanning, or
    /// propagates any error returned by the underlying secret scanner.
    pub fn seal_text(
        &mut self,
        input: &str,
        opts: &AirlockOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<SealReport> {
        cancel.check()?;
        let mut candidates: Vec<CandidateSpan> = Vec::new();

        // Priority 0: High-signal secret rules from `secret-scan`.
        let secret_spans = scan_secret_spans(input, cancel)?;
        for span in secret_spans {
            let (start, end) = if span.rule_id == "generic-secret-assign" {
                narrow_assignment_value_span(input, span.start, span.end)
            } else {
                (span.start, span.end)
            };
            if start < end && !is_airlock_token(&input[start..end]) {
                candidates.push(CandidateSpan {
                    start,
                    end,
                    priority: 0,
                    rule_id: span.rule_id,
                    label: span.label,
                    severity: span.severity,
                });
            }
        }

        // Priority 1: `.env`-style secret key assignments.
        if opts.include_dotenv_keys {
            cancel.check()?;
            collect_dotenv_candidates(input, &mut candidates);
        }

        // Priority 2: Common PII patterns.
        if opts.include_pii {
            cancel.check()?;
            collect_pii_candidates(input, &mut candidates);
        }

        // Resolve overlaps strictly by priority tier (lower number wins), then earlier start,
        // then longer span.
        candidates.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| a.start.cmp(&b.start))
                .then_with(|| b.end.cmp(&a.end))
        });

        let mut accepted: Vec<CandidateSpan> = Vec::new();
        for cand in candidates {
            if accepted
                .iter()
                .any(|existing| cand.start < existing.end && cand.end > existing.start)
            {
                continue;
            }
            accepted.push(cand);
        }
        accepted.sort_by_key(|span| span.start);

        let mut sealed_text = String::with_capacity(input.len());
        let mut cursor = 0usize;
        let mut call_counts: HashMap<usize, usize> = HashMap::new();
        let mut call_order: Vec<usize> = Vec::new();

        for span in accepted {
            cancel.check()?;
            sealed_text.push_str(&input[cursor..span.start]);
            let raw_secret = &input[span.start..span.end];
            let entry_idx = self.intern_secret(raw_secret, span.rule_id, span.label, span.severity);
            let token = &self.entries[entry_idx].token;
            sealed_text.push_str(token);
            if let Some(count) = call_counts.get_mut(&entry_idx) {
                *count += 1;
            } else {
                call_counts.insert(entry_idx, 1);
                call_order.push(entry_idx);
            }
            cursor = span.end;
        }
        sealed_text.push_str(&input[cursor..]);

        let mut total_replacements = 0usize;
        let mut replacements = Vec::with_capacity(call_order.len());
        for idx in call_order {
            let count = call_counts.get(&idx).copied().unwrap_or(0);
            total_replacements += count;
            let entry = &self.entries[idx];
            replacements.push(AirlockReplacementMeta {
                token: entry.token.clone(),
                rule_id: entry.rule_id.clone(),
                label: entry.label.clone(),
                severity: entry.severity.clone(),
                count,
                masked_preview: entry.masked_preview.clone(),
            });
        }

        Ok(SealReport {
            sealed_text,
            total_replacements,
            unique_secrets: replacements.len(),
            replacements,
        })
    }

    /// Restores known `__FK_<KIND>_<NN>__` tokens in `input` back to their original values,
    /// recording any unknown tokens in [`UnsealReport::unresolved_tokens`].
    #[must_use]
    pub fn unseal_text(&self, input: &str) -> UnsealReport {
        let re = token_regex();
        let mut unsealed_text = String::with_capacity(input.len());
        let mut cursor = 0usize;
        let mut restored_count = 0usize;
        let mut unresolved_tokens = Vec::new();
        let mut seen_unresolved = HashSet::new();

        for m in re.find_iter(input) {
            unsealed_text.push_str(&input[cursor..m.start()]);
            let token = m.as_str();
            if let Some(&idx) = self.token_to_index.get(token) {
                unsealed_text.push_str(self.entries[idx].raw_value.as_str());
                restored_count += 1;
            } else {
                unsealed_text.push_str(token);
                if seen_unresolved.insert(token.to_owned()) {
                    unresolved_tokens.push(token.to_owned());
                }
            }
            cursor = m.end();
        }
        unsealed_text.push_str(&input[cursor..]);

        UnsealReport {
            unsealed_text,
            restored_count,
            unresolved_tokens,
        }
    }

    /// Returns safe metadata for every secret stored in this vault (never exposes raw values).
    #[must_use]
    pub fn metadata(&self) -> Vec<AirlockReplacementMeta> {
        self.entries
            .iter()
            .map(|e| AirlockReplacementMeta {
                token: e.token.clone(),
                rule_id: e.rule_id.clone(),
                label: e.label.clone(),
                severity: e.severity.clone(),
                count: e.count,
                masked_preview: e.masked_preview.clone(),
            })
            .collect()
    }

    /// Generates a cryptographically random 256-bit vault encryption key wrapped in `Zeroizing`.
    #[must_use]
    pub fn generate_key() -> Zeroizing<[u8; 32]> {
        let mut key = Zeroizing::new([0u8; 32]);
        rand::rng().fill(key.as_mut());
        key
    }

    /// Derives a 256-bit vault key from `passphrase` and a 16-byte `salt` using
    /// PBKDF2-HMAC-SHA256.
    #[must_use]
    pub fn derive_key_from_passphrase(passphrase: &str, salt: &[u8; 16]) -> Zeroizing<[u8; 32]> {
        let mut key = Zeroizing::new([0u8; 32]);
        pbkdf2_hmac::<Sha256>(passphrase.as_bytes(), salt, PBKDF2_ITERATIONS, key.as_mut());
        key
    }

    /// Encrypts the vault with AES-256-GCM using `key` and returns a versioned JSON envelope.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::Execution`] if payload encoding, AES-256-GCM encryption, or JSON
    /// envelope serialization fails.
    pub fn to_encrypted_json(&self, key: &[u8; 32]) -> ToolResult<String> {
        let (nonce_raw, ciphertext) = self.encrypt_payload(key)?;
        let envelope = KeyEncryptedEnvelope {
            version: VAULT_VERSION,
            alg: VAULT_ALG.to_owned(),
            nonce_b64: STANDARD.encode(nonce_raw),
            ciphertext_b64: STANDARD.encode(ciphertext),
        };
        serde_json::to_string_pretty(&envelope)
            .map_err(|e| ToolError::Execution(format!("failed to serialize vault envelope: {e}")))
    }

    /// Decrypts and restores a vault previously serialized with [`Self::to_encrypted_json`].
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if `raw` is not a valid envelope, uses an unsupported
    /// version or algorithm, contains invalid base64/nonce data, or fails authentication or
    /// payload decoding; returns [`ToolError::Execution`] if cipher initialization fails.
    pub fn from_encrypted_json(raw: &str, key: &[u8; 32]) -> ToolResult<Self> {
        let envelope: KeyEncryptedEnvelope = serde_json::from_str(raw).map_err(|e| {
            ToolError::InvalidInput(format!("invalid encrypted vault envelope: {e}"))
        })?;
        if envelope.version != VAULT_VERSION {
            return Err(ToolError::InvalidInput(format!(
                "unsupported vault version `{}`",
                envelope.version
            )));
        }
        if envelope.alg != VAULT_ALG {
            return Err(ToolError::InvalidInput(format!(
                "unsupported vault algorithm `{}`",
                envelope.alg
            )));
        }
        Self::decrypt_payload(key, &envelope.nonce_b64, &envelope.ciphertext_b64)
    }

    /// Encrypts the vault with a passphrase using a random 16-byte salt (PBKDF2-HMAC-SHA256) and
    /// AES-256-GCM.
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if `passphrase` is empty, or [`ToolError::Execution`]
    /// if payload encoding, AES-256-GCM encryption, or JSON envelope serialization fails.
    pub fn to_passphrase_encrypted_json(&self, passphrase: &str) -> ToolResult<String> {
        if passphrase.is_empty() {
            return Err(ToolError::InvalidInput(
                "vault passphrase must not be empty".to_owned(),
            ));
        }
        let mut salt = [0u8; SALT_LEN];
        rand::rng().fill(&mut salt);
        let key = Self::derive_key_from_passphrase(passphrase, &salt);
        let (nonce_raw, ciphertext) = self.encrypt_payload(&key)?;
        let envelope = PassphraseEncryptedEnvelope {
            version: VAULT_VERSION,
            alg: VAULT_ALG.to_owned(),
            kdf: VAULT_KDF.to_owned(),
            salt_b64: STANDARD.encode(salt),
            nonce_b64: STANDARD.encode(nonce_raw),
            ciphertext_b64: STANDARD.encode(ciphertext),
        };
        serde_json::to_string_pretty(&envelope)
            .map_err(|e| ToolError::Execution(format!("failed to serialize vault envelope: {e}")))
    }

    /// Decrypts and restores a vault previously serialized with
    /// [`Self::to_passphrase_encrypted_json`].
    ///
    /// # Errors
    ///
    /// Returns [`ToolError::InvalidInput`] if `passphrase` is empty, `raw` is malformed, uses an
    /// unsupported version/algorithm/KDF, has an invalid salt/nonce/ciphertext, or fails
    /// decryption; returns [`ToolError::Execution`] if cipher initialization fails.
    pub fn from_passphrase_encrypted_json(raw: &str, passphrase: &str) -> ToolResult<Self> {
        if passphrase.is_empty() {
            return Err(ToolError::InvalidInput(
                "vault passphrase must not be empty".to_owned(),
            ));
        }
        let envelope: PassphraseEncryptedEnvelope = serde_json::from_str(raw).map_err(|e| {
            ToolError::InvalidInput(format!("invalid passphrase vault envelope: {e}"))
        })?;
        if envelope.version != VAULT_VERSION {
            return Err(ToolError::InvalidInput(format!(
                "unsupported vault version `{}`",
                envelope.version
            )));
        }
        if envelope.alg != VAULT_ALG {
            return Err(ToolError::InvalidInput(format!(
                "unsupported vault algorithm `{}`",
                envelope.alg
            )));
        }
        if envelope.kdf != VAULT_KDF {
            return Err(ToolError::InvalidInput(format!(
                "unsupported vault KDF `{}`",
                envelope.kdf
            )));
        }
        let salt_bytes = STANDARD
            .decode(envelope.salt_b64.trim())
            .map_err(|e| ToolError::InvalidInput(format!("invalid base64 salt: {e}")))?;
        let salt: [u8; SALT_LEN] = salt_bytes
            .as_slice()
            .try_into()
            .map_err(|_| ToolError::InvalidInput("vault salt must be 16 bytes".to_owned()))?;
        let key = Self::derive_key_from_passphrase(passphrase, &salt);
        Self::decrypt_payload(&key, &envelope.nonce_b64, &envelope.ciphertext_b64)
    }

    fn intern_secret(
        &mut self,
        raw_secret: &str,
        rule_id: &str,
        label: &str,
        severity: &str,
    ) -> usize {
        if let Some(idx) = self
            .entries
            .iter()
            .position(|entry| entry.raw_value.as_str() == raw_secret)
        {
            self.entries[idx].count += 1;
            return idx;
        }

        let kind = token_kind_for_rule(rule_id);
        let next_seq = self
            .kind_counters
            .entry(kind.to_owned())
            .and_modify(|n| *n += 1)
            .or_insert(1);
        let token = format!("__FK_{kind}_{next_seq:02}__");
        let idx = self.entries.len();
        self.token_to_index.insert(token.clone(), idx);
        self.entries.push(VaultEntry {
            token,
            raw_value: Zeroizing::new(raw_secret.to_owned()),
            rule_id: rule_id.to_owned(),
            label: label.to_owned(),
            severity: severity.to_owned(),
            masked_preview: mask_preview(raw_secret),
            count: 1,
        });
        idx
    }

    fn encrypt_payload(&self, key: &[u8; 32]) -> ToolResult<([u8; NONCE_LEN], Vec<u8>)> {
        let payload = SerializedVaultPayload {
            entries: self
                .entries
                .iter()
                .map(|e| SerializedEntry {
                    token: e.token.clone(),
                    raw_value: e.raw_value.as_str().to_owned(),
                    rule_id: e.rule_id.clone(),
                    label: e.label.clone(),
                    severity: e.severity.clone(),
                    masked_preview: e.masked_preview.clone(),
                    count: e.count,
                })
                .collect(),
            kind_counters: self.kind_counters.clone(),
        };
        let plaintext =
            Zeroizing::new(serde_json::to_vec(&payload).map_err(|e| {
                ToolError::Execution(format!("failed to encode vault payload: {e}"))
            })?);

        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| ToolError::Execution(format!("AES-256-GCM key init failed: {e}")))?;
        let mut nonce_raw = [0u8; NONCE_LEN];
        rand::rng().fill(&mut nonce_raw);
        let nonce = Nonce::try_from(&nonce_raw[..])
            .map_err(|e| ToolError::Execution(format!("nonce init failed: {e}")))?;
        let ciphertext = cipher
            .encrypt(&nonce, plaintext.as_slice())
            .map_err(|_| ToolError::Execution("AES-256-GCM encryption failed".to_owned()))?;
        Ok((nonce_raw, ciphertext))
    }

    fn decrypt_payload(key: &[u8; 32], nonce_b64: &str, ciphertext_b64: &str) -> ToolResult<Self> {
        let nonce_bytes = STANDARD
            .decode(nonce_b64.trim())
            .map_err(|e| ToolError::InvalidInput(format!("invalid base64 nonce: {e}")))?;
        if nonce_bytes.len() != NONCE_LEN {
            return Err(ToolError::InvalidInput(
                "vault nonce must be 12 bytes".to_owned(),
            ));
        }
        let ciphertext = STANDARD
            .decode(ciphertext_b64.trim())
            .map_err(|e| ToolError::InvalidInput(format!("invalid base64 ciphertext: {e}")))?;

        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| ToolError::Execution(format!("AES-256-GCM key init failed: {e}")))?;
        let nonce = Nonce::try_from(nonce_bytes.as_slice())
            .map_err(|e| ToolError::InvalidInput(format!("invalid 12-byte nonce: {e}")))?;
        let plaintext =
            Zeroizing::new(cipher.decrypt(&nonce, ciphertext.as_slice()).map_err(|_| {
                ToolError::InvalidInput(
                    "vault decryption failed (wrong key/passphrase or tampered ciphertext)"
                        .to_owned(),
                )
            })?);

        let payload: SerializedVaultPayload = serde_json::from_slice(&plaintext).map_err(|e| {
            ToolError::InvalidInput(format!("corrupted decrypted vault payload: {e}"))
        })?;

        let mut token_to_index = HashMap::with_capacity(payload.entries.len());
        let mut entries = Vec::with_capacity(payload.entries.len());
        for (idx, item) in payload.entries.into_iter().enumerate() {
            token_to_index.insert(item.token.clone(), idx);
            entries.push(VaultEntry {
                token: item.token,
                raw_value: Zeroizing::new(item.raw_value),
                rule_id: item.rule_id,
                label: item.label,
                severity: item.severity,
                masked_preview: item.masked_preview,
                count: item.count,
            });
        }

        Ok(Self {
            entries,
            token_to_index,
            kind_counters: payload.kind_counters,
        })
    }
}

fn token_kind_for_rule(rule_id: &str) -> &'static str {
    match rule_id {
        "private-key" => "PRIVKEY",
        "aws-access-key" => "AWS_KEY",
        "github-token" => "GITHUB",
        "gitlab-token" => "GITLAB",
        "stripe-key" => "STRIPE",
        "anthropic-key" => "ANTHROPIC",
        "openai-key" => "OPENAI",
        "slack-token" => "SLACK",
        "google-api-key" => "GOOGLE_KEY",
        "jwt-token" => "JWT",
        "db-uri-password" => "DB_URI",
        "generic-secret-assign" => "SECRET",
        "dotenv-secret" => "ENV",
        "pii-email" => "EMAIL",
        "pii-ipv4" => "IPV4",
        "pii-phone" => "PHONE",
        "pii-credit-card" => "CARD",
        _ => "SECRET",
    }
}

fn token_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"__FK_[A-Z0-9_]+__").unwrap_or_else(|_| unreachable!("static regex"))
    })
}

fn is_airlock_token(s: &str) -> bool {
    let trimmed = s.trim();
    token_regex()
        .find(trimmed)
        .is_some_and(|m| m.start() == 0 && m.end() == trimmed.len())
}

/// Narrows a `key = "value"` / `"key": "value"` match down to just the inner secret value so
/// surrounding key names and quotes remain intact.
fn narrow_assignment_value_span(input: &str, start: usize, end: usize) -> (usize, usize) {
    let slice = &input[start..end];
    let Some(sep_rel) = slice.find(['=', ':']) else {
        return (start, end);
    };
    let mut val_start = start + sep_rel + 1;
    let mut val_end = end;
    while val_start < val_end && input.as_bytes()[val_start].is_ascii_whitespace() {
        val_start += 1;
    }
    while val_end > val_start && input.as_bytes()[val_end - 1].is_ascii_whitespace() {
        val_end -= 1;
    }
    if val_end - val_start >= 2 {
        let first = input.as_bytes()[val_start];
        let last = input.as_bytes()[val_end - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            val_start += 1;
            val_end -= 1;
        }
    }
    (val_start, val_end)
}

fn is_sensitive_env_key(key: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "SECRET",
        "TOKEN",
        "PASSWORD",
        "PASSWD",
        "API_KEY",
        "APIKEY",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "CLIENT_SECRET",
        "DSN",
        "AUTH",
    ];
    let upper = key.to_ascii_uppercase();
    KEYWORDS.iter().any(|kw| upper.contains(kw))
}

fn is_placeholder_value(val: &str) -> bool {
    let trimmed = val.trim();
    if trimmed.is_empty() || is_airlock_token(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "changeme"
            | "change-me"
            | "change_me"
            | "placeholder"
            | "example"
            | "none"
            | "null"
            | "todo"
            | "tbd"
            | "xxx"
    ) || lower.starts_with("your_")
        || lower.starts_with("your-")
        || (trimmed.starts_with('<') && trimmed.ends_with('>'))
        || (trimmed.starts_with("${") && trimmed.ends_with('}'))
}

fn collect_dotenv_candidates(input: &str, out: &mut Vec<CandidateSpan>) {
    let mut line_start = 0usize;
    for raw_line in input.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed_start_ws = line.len() - line.trim_start().len();
        let trimmed = &line[trimmed_start_ws..];
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            let after_export = trimmed
                .strip_prefix("export ")
                .or_else(|| trimmed.strip_prefix("export\t"))
                .unwrap_or(trimmed);
            let export_offset = line.len() - after_export.len();
            if let Some(eq_rel) = after_export.find('=') {
                let key = after_export[..eq_rel].trim();
                let valid_key = !key.is_empty()
                    && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !key.as_bytes()[0].is_ascii_digit();
                if valid_key && is_sensitive_env_key(key) {
                    let val_region_start = line_start + export_offset + eq_rel + 1;
                    let val_region_end = line_start + line.len();
                    if let Some((vs, ve)) =
                        extract_dotenv_value_span(input, val_region_start, val_region_end)
                    {
                        let val_str = &input[vs..ve];
                        if !is_placeholder_value(val_str) {
                            out.push(CandidateSpan {
                                start: vs,
                                end: ve,
                                priority: 1,
                                rule_id: "dotenv-secret",
                                label: "Dotenv Secret Key Value",
                                severity: "MEDIUM",
                            });
                        }
                    }
                }
            }
        }
        line_start += raw_line.len();
    }
}

fn extract_dotenv_value_span(input: &str, start: usize, end: usize) -> Option<(usize, usize)> {
    let mut s = start;
    let mut e = end;
    let bytes = input.as_bytes();
    while s < e && bytes[s].is_ascii_whitespace() {
        s += 1;
    }
    while e > s && bytes[e - 1].is_ascii_whitespace() {
        e -= 1;
    }
    if s >= e {
        return None;
    }
    let first = bytes[s];
    if first == b'"' || first == b'\'' {
        let quote = first;
        let inner_start = s + 1;
        let mut i = inner_start;
        while i < e {
            if bytes[i] == b'\\' && quote == b'"' && i + 1 < e {
                i += 2;
                continue;
            }
            if bytes[i] == quote {
                return (inner_start < i).then_some((inner_start, i));
            }
            i += 1;
        }
        return None;
    }
    // Unquoted value: stop before an inline `#` comment preceded by whitespace.
    let slice = &input[s..e];
    let mut effective_end = e;
    for (idx, b) in slice.bytes().enumerate() {
        if b == b'#' && idx > 0 && slice.as_bytes()[idx - 1].is_ascii_whitespace() {
            effective_end = s + idx;
            break;
        }
    }
    while effective_end > s && bytes[effective_end - 1].is_ascii_whitespace() {
        effective_end -= 1;
    }
    (s < effective_end).then_some((s, effective_end))
}

struct PiiRegexSet {
    email: Regex,
    ipv4: Regex,
    credit_card: Regex,
    phone: Regex,
}

fn pii_regexes() -> &'static PiiRegexSet {
    static SET: OnceLock<PiiRegexSet> = OnceLock::new();
    SET.get_or_init(|| PiiRegexSet {
        email: Regex::new(r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b")
            .unwrap_or_else(|_| unreachable!("static email regex")),
        ipv4: Regex::new(
            r"\b(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\b",
        )
        .unwrap_or_else(|_| unreachable!("static ipv4 regex")),
        credit_card: Regex::new(r"\b(?:\d[ \-]?){13,19}\b")
            .unwrap_or_else(|_| unreachable!("static cc regex")),
        phone: Regex::new(
            r"(?:\+\d{1,3}[\s.\-]?)?(?:\(\d{2,4}\)[\s.\-]?|\d{3}[\s.\-])\d{3}[\s.\-]\d{4}\b",
        )
        .unwrap_or_else(|_| unreachable!("static phone regex")),
    })
}

fn luhn_valid(candidate: &str) -> bool {
    let digits: Vec<u32> = candidate.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for &d in digits.iter().rev() {
        let mut val = d;
        if double {
            val *= 2;
            if val > 9 {
                val -= 9;
            }
        }
        sum += val;
        double = !double;
    }
    sum.is_multiple_of(10)
}

fn collect_pii_candidates(input: &str, out: &mut Vec<CandidateSpan>) {
    let re = pii_regexes();
    for m in re.email.find_iter(input) {
        out.push(CandidateSpan {
            start: m.start(),
            end: m.end(),
            priority: 2,
            rule_id: "pii-email",
            label: "Email Address",
            severity: "LOW",
        });
    }
    for m in re.credit_card.find_iter(input) {
        let trimmed = m.as_str().trim_end();
        if luhn_valid(trimmed) {
            out.push(CandidateSpan {
                start: m.start(),
                end: m.start() + trimmed.len(),
                priority: 2,
                rule_id: "pii-credit-card",
                label: "Payment Card Number",
                severity: "HIGH",
            });
        }
    }
    for m in re.ipv4.find_iter(input) {
        out.push(CandidateSpan {
            start: m.start(),
            end: m.end(),
            priority: 2,
            rule_id: "pii-ipv4",
            label: "IPv4 Address",
            severity: "LOW",
        });
    }
    for m in re.phone.find_iter(input) {
        let digit_count = m.as_str().bytes().filter(u8::is_ascii_digit).count();
        if digit_count >= 10 {
            out.push(CandidateSpan {
                start: m.start(),
                end: m.end(),
                priority: 2,
                rule_id: "pii-phone",
                label: "Phone Number",
                severity: "LOW",
            });
        }
    }
}
