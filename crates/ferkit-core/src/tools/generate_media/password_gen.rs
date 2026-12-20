//! Password, API Token, BIP-39 Mnemonic Generator & Strength Auditor (`password-gen`).

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use bip39::{Language, Mnemonic, MnemonicType, Seed};
use rand::Rng;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput};

const UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const DIGITS: &[u8] = b"0123456789";
const SYMBOLS: &[u8] = b"!@#$%^&*()-_=+[]{};:,.?";
const AMBIGUOUS: &[u8] = b"0O1lI|";

/// Generates cryptographically strong passwords, random hex/Base64 API tokens, BIP-39 mnemonics
/// (English or Simplified Chinese), or audits an input password's entropy and strength.
pub struct PasswordGenTool;

impl Tool for PasswordGenTool {
    fn id(&self) -> &'static str {
        "password-gen"
    }

    fn name(&self) -> &'static str {
        "Password / Token / BIP-39 & Audit"
    }

    fn summary(&self) -> &'static str {
        "Generate strong passwords, API tokens, or BIP-39 mnemonics (EN/ZH), or audit password entropy"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["pwgen", "token-gen", "bip39", "mnemonic", "password-audit"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "password", "token", "secret", "bip39", "mnemonic", "seed", "entropy", "strength",
            "audit",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Generate password, API token, BIP-39 mnemonic, or audit input password strength",
                vec![
                    "password",
                    "token-urlsafe",
                    "token-hex",
                    "token-base64",
                    "bip39-12",
                    "bip39-24",
                    "bip39-zh-12",
                    "audit",
                ],
                "password",
            ),
            OptionSpec::int_opt(
                "length",
                "Length / Bytes",
                "Password character length (or raw random byte length for tokens)",
                20,
                Some(8),
                Some(128),
            ),
            OptionSpec::int_opt(
                "count",
                "Count",
                "Number of passwords or tokens to generate",
                5,
                Some(1),
                Some(50),
            ),
            OptionSpec::bool_opt(
                "symbols",
                "Include Symbols",
                "Include punctuation symbols in generated passwords",
                true,
            ),
            OptionSpec::bool_opt(
                "exclude_ambiguous",
                "Exclude Ambiguous",
                "Exclude visually ambiguous characters (`0O1lI|`)",
                true,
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
        let mode = options.get_str("mode", "password");
        let length = options.get_i64("length", 20).clamp(8, 128) as usize;
        let count = options.get_i64("count", 5).clamp(1, 50) as usize;
        let symbols = options.get_bool("symbols", true);
        let exclude_ambiguous = options.get_bool("exclude_ambiguous", true);

        let mut rng = rand::rng();

        match mode {
            "password" => {
                let mut charset: Vec<u8> = Vec::new();
                charset.extend_from_slice(UPPER);
                charset.extend_from_slice(LOWER);
                charset.extend_from_slice(DIGITS);
                if symbols {
                    charset.extend_from_slice(SYMBOLS);
                }
                if exclude_ambiguous {
                    charset.retain(|b| !AMBIGUOUS.contains(b));
                }
                let entropy_bits = (length as f64) * (charset.len() as f64).log2();
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    let pw: String = (0..length)
                        .map(|_| charset[rng.random_range(0..charset.len())] as char)
                        .collect();
                    items.push(pw);
                }
                Ok(ToolOutput::with_structured(
                    items.join("\n"),
                    json!({
                        "mode": mode,
                        "length": length,
                        "pool_size": charset.len(),
                        "entropy_bits": (entropy_bits * 10.0).round() / 10.0,
                        "items": items,
                    }),
                ))
            }
            "token-urlsafe" | "token-hex" | "token-base64" => {
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    let mut buf = vec![0u8; length];
                    rng.fill(&mut buf[..]);
                    let encoded = match mode {
                        "token-hex" => hex::encode(&buf),
                        "token-base64" => STANDARD.encode(&buf),
                        _ => URL_SAFE_NO_PAD.encode(&buf),
                    };
                    items.push(encoded);
                }
                Ok(ToolOutput::with_structured(
                    items.join("\n"),
                    json!({
                        "mode": mode,
                        "random_bytes": length,
                        "entropy_bits": length * 8,
                        "items": items,
                    }),
                ))
            }
            "bip39-12" | "bip39-24" | "bip39-zh-12" => {
                let (mtype, lang) = match mode {
                    "bip39-24" => (MnemonicType::Words24, Language::English),
                    "bip39-zh-12" => (MnemonicType::Words12, Language::ChineseSimplified),
                    _ => (MnemonicType::Words12, Language::English),
                };
                let mnemonic = Mnemonic::new(mtype, lang);
                let phrase = mnemonic.phrase().to_owned();
                let entropy_hex = hex::encode(mnemonic.entropy());
                let seed = Seed::new(&mnemonic, "");
                let seed_hex = hex::encode(seed.as_bytes());
                let text = format!(
                    "Mnemonic ({mode}):\n{phrase}\n\nEntropy (hex): {entropy_hex}\nBIP-39 Seed  : {seed_hex}"
                );
                Ok(ToolOutput::with_structured(
                    text,
                    json!({
                        "mode": mode,
                        "phrase": phrase,
                        "word_count": phrase.split_whitespace().count(),
                        "entropy_hex": entropy_hex,
                        "seed_hex": seed_hex,
                    }),
                ))
            }
            "audit" => {
                let candidate = input.try_to_text()?;
                let pw = candidate
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim_end_matches('\r');
                if pw.is_empty() {
                    return Err(ToolError::InvalidInput(
                        "enter a password in the input editor to audit its strength".to_owned(),
                    ));
                }
                Ok(audit_password(pw))
            }
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn audit_password(pw: &str) -> ToolOutput {
    let chars: Vec<char> = pw.chars().collect();
    let len = chars.len();
    let has_lower = chars.iter().any(|c| c.is_ascii_lowercase());
    let has_upper = chars.iter().any(|c| c.is_ascii_uppercase());
    let has_digit = chars.iter().any(|c| c.is_ascii_digit());
    let has_symbol = chars
        .iter()
        .any(|c| c.is_ascii_punctuation() || c.is_ascii_whitespace());
    let has_unicode = chars.iter().any(|c| !c.is_ascii());

    let mut pool = 0u32;
    if has_lower {
        pool += 26;
    }
    if has_upper {
        pool += 26;
    }
    if has_digit {
        pool += 10;
    }
    if has_symbol {
        pool += 33;
    }
    if has_unicode {
        pool += 64;
    }
    let pool = pool.max(1);
    let raw_entropy = (len as f64) * (f64::from(pool)).log2();

    let mut warnings = Vec::new();
    let lower_pw = pw.to_ascii_lowercase();
    let mut penalty = 0.0f64;

    if len < 12 {
        warnings.push("Shorter than 12 characters — increase length for strong offline resistance");
    }
    if [
        "password", "123456", "qwerty", "admin", "letmein", "welcome", "iloveyou", "abc123",
    ]
    .iter()
    .any(|pat| lower_pw.contains(pat))
    {
        warnings.push("Contains a very common dictionary or keyboard pattern");
        penalty += 30.0;
    }
    let unique_chars: std::collections::HashSet<char> = chars.iter().copied().collect();
    if len >= 6 && unique_chars.len() * 2 < len {
        warnings.push("High character repetition lowers effective entropy");
        penalty += 15.0;
    }

    let effective_entropy = (raw_entropy - penalty).max(0.0);
    let rating = if effective_entropy >= 90.0 {
        "Very Strong"
    } else if effective_entropy >= 65.0 {
        "Strong"
    } else if effective_entropy >= 45.0 {
        "Moderate"
    } else if effective_entropy >= 28.0 {
        "Weak"
    } else {
        "Very Weak"
    };

    // Offline GPU guess rate baseline: 1e10 fast hashes/sec (MD5/SHA256) vs 1e4 slow KDF (Argon2/bcrypt).
    let combinations = 2.0f64.powf(effective_entropy.min(200.0));
    let fast_secs = combinations / 1e10 / 2.0;
    let slow_secs = combinations / 1e4 / 2.0;

    let structured = json!({
        "mode": "audit",
        "length": len,
        "unique_chars": unique_chars.len(),
        "pool_size": pool,
        "raw_entropy_bits": (raw_entropy * 10.0).round() / 10.0,
        "effective_entropy_bits": (effective_entropy * 10.0).round() / 10.0,
        "rating": rating,
        "classes": {
            "lowercase": has_lower,
            "uppercase": has_upper,
            "digits": has_digit,
            "symbols": has_symbol,
            "non_ascii": has_unicode,
        },
        "crack_time_fast_hash": human_duration(fast_secs),
        "crack_time_slow_kdf": human_duration(slow_secs),
        "warnings": warnings,
    });

    let mut report = vec![
        format!("Strength Rating     : {rating}"),
        format!(
            "Length              : {len} chars ({} unique)",
            unique_chars.len()
        ),
        format!("Character Pool      : {pool}"),
        format!(
            "Effective Entropy   : {:.1} bits (raw {:.1} bits)",
            effective_entropy, raw_entropy
        ),
        format!(
            "Est. Crack (Fast)   : {} (@ 10B guesses/s)",
            human_duration(fast_secs)
        ),
        format!(
            "Est. Crack (Argon2) : {} (@ 10k guesses/s)",
            human_duration(slow_secs)
        ),
    ];
    if !warnings.is_empty() {
        report.push(String::new());
        report.push("Warnings:".to_owned());
        for w in &warnings {
            report.push(format!("- {w}"));
        }
    }

    ToolOutput::with_structured(report.join("\n"), structured)
}

fn human_duration(secs: f64) -> String {
    if secs < 1.0 {
        "< 1 second".to_owned()
    } else if secs < 60.0 {
        format!("{:.1} seconds", secs)
    } else if secs < 3600.0 {
        format!("{:.1} minutes", secs / 60.0)
    } else if secs < 86_400.0 {
        format!("{:.1} hours", secs / 3600.0)
    } else if secs < 86_400.0 * 365.25 {
        format!("{:.1} days", secs / 86_400.0)
    } else if secs < 86_400.0 * 365.25 * 1_000.0 {
        format!("{:.1} years", secs / (86_400.0 * 365.25))
    } else if secs < 86_400.0 * 365.25 * 1_000_000_000.0 {
        format!("{:.2e} years", secs / (86_400.0 * 365.25))
    } else {
        "centuries+ (> 10^9 years)".to_owned()
    }
}
