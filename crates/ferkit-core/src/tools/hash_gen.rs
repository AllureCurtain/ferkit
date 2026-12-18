//! Cryptographic hash / HMAC / checksum / identifier suite:
//! `BLAKE3`, `SHA-256`, `SHA-512`, `SHA3-256`, `SHA3-512`, `Keccak-256`, `BLAKE2b`, `SM3`,
//! `SHA-1`, `MD5`, `CRC32`, `Adler-32`, `MurmurHash3`, `Luhn`, `IBAN`, `Hash Identifier`,
//! plus UUID / ULID / Secret generator.

use blake2::Blake2b512;
use hmac::{Hmac, KeyInit, Mac, SimpleHmac};
use md5::Md5;
use rand::Rng;
use serde_json::json;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use sha3::{Keccak256, Sha3_256, Sha3_512};
use sm3::Sm3;
use ulid::Ulid;
use uuid::Uuid;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

/// Computes streaming cryptographic digests, HMACs, non-crypto checksums, Luhn/IBAN checks,
/// and heuristic hash-type identification directly over `Rope` or 64 KiB file chunks.
pub struct HashTool;

impl Tool for HashTool {
    fn id(&self) -> &'static str {
        "hash"
    }

    fn name(&self) -> &'static str {
        "Hash, HMAC & Checksum"
    }

    fn summary(&self) -> &'static str {
        "Compute SHA-256/512, SHA3, Keccak-256, BLAKE3/2b, SM3, MD5, CRC32, Adler32, Murmur3, Luhn, IBAN, or identify hash type"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::CryptoAuth
    }

    fn aliases(&self) -> &'static [&'static str] {
        &[
            "sha256",
            "sha1",
            "sha3",
            "keccak256",
            "blake3",
            "blake2b",
            "sm3",
            "md5",
            "crc32",
            "adler32",
            "murmur3",
            "luhn",
            "iban",
            "hash-id",
            "digest",
        ]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "hash", "sha256", "sha512", "sha3", "keccak", "ethereum", "sha1", "blake3", "blake2b",
            "sm3", "gm", "md5", "crc32", "adler32", "murmur3", "luhn", "iban", "identify", "hmac",
            "checksum",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "algorithm",
                "Algorithm",
                "Digest, checksum validator, or `identify` to guess a hash's algorithm",
                vec![
                    "sha256",
                    "blake3",
                    "sha512",
                    "sha3-256",
                    "sha3-512",
                    "keccak256",
                    "blake2b",
                    "sm3",
                    "sha1",
                    "md5",
                    "crc32",
                    "adler32",
                    "murmur3",
                    "luhn",
                    "iban",
                    "identify",
                    "all",
                ],
                "sha256",
            ),
            OptionSpec::text_opt(
                "hmac_key",
                "HMAC Key (Optional)",
                "When non-empty, computes keyed HMAC (or BLAKE3 keyed MAC for a 32-byte/64-hex key)",
                "",
            )
            .as_secret(),
            OptionSpec::bool_opt(
                "uppercase",
                "Uppercase Hex",
                "Format hexadecimal digest in uppercase",
                false,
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
        let alg = options.get_str("algorithm", "sha256");
        let hmac_key = options.get_str("hmac_key", "");
        let upper = options.get_bool("uppercase", false);

        if alg == "luhn" {
            let raw = input.try_borrow_text()?;
            return run_luhn(&raw);
        }
        if alg == "iban" {
            let raw = input.try_borrow_text()?;
            return run_iban(&raw);
        }
        if alg == "identify" {
            let raw = input.try_borrow_text()?;
            return run_hash_identify(&raw);
        }

        if !hmac_key.is_empty() {
            let (digest_hex, mode, key_derived) = match alg {
                "sha256" => (
                    compute_hmac_streaming::<Sha256>(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "sha512" => (
                    compute_hmac_streaming::<Sha512>(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "sha3-256" => (
                    compute_hmac_streaming::<Sha3_256>(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "sha3-512" => (
                    compute_hmac_streaming::<Sha3_512>(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "blake2b" => (
                    compute_hmac_blake2b_streaming(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "sm3" => (
                    compute_hmac_streaming::<Sm3>(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "sha1" => (
                    compute_hmac_streaming::<Sha1>(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "md5" => (
                    compute_hmac_streaming::<Md5>(hmac_key.as_bytes(), input, cancel)?,
                    "hmac",
                    false,
                ),
                "blake3" => {
                    let (key, derived) = resolve_blake3_mac_key(hmac_key);
                    let mut hasher = blake3::Hasher::new_keyed(&key);
                    input.for_each_chunk(|chunk| {
                        cancel.check()?;
                        hasher.update(chunk);
                        Ok(())
                    })?;
                    let mode_label = if derived {
                        "blake3-derived-keyed-mac"
                    } else {
                        "blake3-keyed-mac"
                    };
                    (hasher.finalize().to_hex().to_string(), mode_label, derived)
                }
                other => {
                    return Err(ToolError::InvalidOption {
                        key: "algorithm".to_owned(),
                        reason: format!(
                            "HMAC/MAC mode supports sha256/sha512/sha3-256/sha3-512/blake2b/sm3/sha1/md5/blake3, got `{other}`"
                        ),
                    });
                }
            };
            let formatted = maybe_upper(digest_hex, upper);
            return Ok(ToolOutput::with_structured(
                formatted.clone(),
                json!({
                    "algorithm": alg,
                    "mode": mode,
                    "key_derived": key_derived,
                    "digest": formatted,
                }),
            ));
        }

        if alg == "all" {
            let mut h256 = Sha256::new();
            let mut h512 = Sha512::new();
            let mut h3_256 = Sha3_256::new();
            let mut hk256 = Keccak256::new();
            let mut hb2 = Blake2b512::new();
            let mut hsm3 = Sm3::new();
            let mut h1 = Sha1::new();
            let mut hb3 = blake3::Hasher::new();
            let mut hm5 = Md5::new();
            let mut hcrc = crc32fast::Hasher::new();
            let mut adler = Adler32::new();

            input.for_each_chunk(|chunk| {
                cancel.check()?;
                h256.update(chunk);
                h512.update(chunk);
                h3_256.update(chunk);
                hk256.update(chunk);
                hb2.update(chunk);
                hsm3.update(chunk);
                h1.update(chunk);
                hb3.update(chunk);
                hm5.update(chunk);
                hcrc.update(chunk);
                adler.update(chunk);
                Ok(())
            })?;

            let structured = json!({
                "blake3": maybe_upper(hb3.finalize().to_hex().to_string(), upper),
                "sha256": maybe_upper(hex_bytes(&h256.finalize()), upper),
                "sha512": maybe_upper(hex_bytes(&h512.finalize()), upper),
                "sha3_256": maybe_upper(hex_bytes(&h3_256.finalize()), upper),
                "keccak256": maybe_upper(hex_bytes(&hk256.finalize()), upper),
                "blake2b": maybe_upper(hex_bytes(&hb2.finalize()), upper),
                "sm3": maybe_upper(hex_bytes(&hsm3.finalize()), upper),
                "sha1": maybe_upper(hex_bytes(&h1.finalize()), upper),
                "md5": maybe_upper(hex_bytes(&hm5.finalize()), upper),
                "crc32": maybe_upper(format!("{:08x}", hcrc.finalize()), upper),
                "adler32": maybe_upper(format!("{:08x}", adler.finish()), upper),
            });
            let pretty = serde_json::to_string_pretty(&structured)
                .map_err(|e| ToolError::Execution(e.to_string()))?;
            return Ok(ToolOutput::with_structured(pretty, structured));
        }

        let digest_hex = match alg {
            "sha256" => compute_digest_streaming::<Sha256>(input, cancel)?,
            "sha512" => compute_digest_streaming::<Sha512>(input, cancel)?,
            "sha3-256" => compute_digest_streaming::<Sha3_256>(input, cancel)?,
            "sha3-512" => compute_digest_streaming::<Sha3_512>(input, cancel)?,
            "keccak256" => compute_digest_streaming::<Keccak256>(input, cancel)?,
            "blake2b" => compute_digest_streaming::<Blake2b512>(input, cancel)?,
            "sm3" => compute_digest_streaming::<Sm3>(input, cancel)?,
            "sha1" => compute_digest_streaming::<Sha1>(input, cancel)?,
            "blake3" => {
                let mut hasher = blake3::Hasher::new();
                input.for_each_chunk(|chunk| {
                    cancel.check()?;
                    hasher.update(chunk);
                    Ok(())
                })?;
                hasher.finalize().to_hex().to_string()
            }
            "md5" => compute_digest_streaming::<Md5>(input, cancel)?,
            "crc32" => {
                let mut hasher = crc32fast::Hasher::new();
                input.for_each_chunk(|chunk| {
                    cancel.check()?;
                    hasher.update(chunk);
                    Ok(())
                })?;
                format!("{:08x}", hasher.finalize())
            }
            "adler32" => {
                let mut adler = Adler32::new();
                input.for_each_chunk(|chunk| {
                    cancel.check()?;
                    adler.update(chunk);
                    Ok(())
                })?;
                format!("{:08x}", adler.finish())
            }
            "murmur3" => {
                let bytes = input.try_to_bytes()?;
                format!("{:08x}", murmur3_x86_32(&bytes, 0))
            }
            other => {
                return Err(ToolError::InvalidOption {
                    key: "algorithm".to_owned(),
                    reason: format!("unknown hash algorithm `{other}`"),
                });
            }
        };
        let formatted = maybe_upper(digest_hex, upper);
        Ok(ToolOutput::with_structured(
            formatted.clone(),
            json!({
                "algorithm": alg,
                "mode": "hash",
                "digest": formatted,
            }),
        ))
    }
}

struct Adler32 {
    a: u32,
    b: u32,
}

impl Adler32 {
    fn new() -> Self {
        Self { a: 1, b: 0 }
    }

    fn update(&mut self, data: &[u8]) {
        const MOD_ADLER: u32 = 65_521;
        for &byte in data {
            self.a = (self.a + byte as u32) % MOD_ADLER;
            self.b = (self.b + self.a) % MOD_ADLER;
        }
    }

    fn finish(&self) -> u32 {
        (self.b << 16) | self.a
    }
}

fn murmur3_x86_32(data: &[u8], seed: u32) -> u32 {
    const C1: u32 = 0xcc9e_2d51;
    const C2: u32 = 0x1b87_3593;
    let mut h1 = seed;
    let (chunks, rem) = data.as_chunks::<4>();
    for chunk in chunks {
        let mut k1 = u32::from_le_bytes(*chunk);
        k1 = k1.wrapping_mul(C1);
        k1 = k1.rotate_left(15);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;
        h1 = h1.rotate_left(13);
        h1 = h1.wrapping_mul(5).wrapping_add(0xe654_6b64);
    }
    let mut k1 = 0u32;
    if rem.len() >= 3 {
        k1 ^= (rem[2] as u32) << 16;
    }
    if rem.len() >= 2 {
        k1 ^= (rem[1] as u32) << 8;
    }
    if !rem.is_empty() {
        k1 ^= rem[0] as u32;
        k1 = k1.wrapping_mul(C1);
        k1 = k1.rotate_left(15);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;
    }
    h1 ^= data.len() as u32;
    h1 ^= h1 >> 16;
    h1 = h1.wrapping_mul(0x85eb_ca6b);
    h1 ^= h1 >> 13;
    h1 = h1.wrapping_mul(0xc2b2_ae35);
    h1 ^= h1 >> 16;
    h1
}

fn run_luhn(raw: &str) -> ToolResult<ToolOutput> {
    let digits: Vec<u32> = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| {
            c.to_digit(10).ok_or_else(|| {
                ToolError::InvalidInput(format!("non-digit character `{c}` in Luhn input"))
            })
        })
        .collect::<ToolResult<_>>()?;
    if digits.len() < 2 {
        return Err(ToolError::InvalidInput(
            "Luhn input must contain at least 2 digits".to_owned(),
        ));
    }

    let sum = luhn_sum(&digits);
    let valid = sum.is_multiple_of(10);
    let check_digit_to_append = {
        let mut with_zero = digits.clone();
        with_zero.push(0);
        (10 - (luhn_sum(&with_zero) % 10)) % 10
    };
    let normalized: String = digits.iter().map(|d| char::from(b'0' + *d as u8)).collect();
    let structured = json!({
        "algorithm": "luhn",
        "digits": normalized,
        "length": digits.len(),
        "valid": valid,
        "checksum_mod10": sum % 10,
        "append_check_digit": check_digit_to_append,
        "with_check_digit": format!("{normalized}{check_digit_to_append}"),
    });
    let pretty = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(pretty, structured))
}

fn luhn_sum(digits: &[u32]) -> u32 {
    let mut sum = 0u32;
    for (idx, &d) in digits.iter().rev().enumerate() {
        if idx % 2 == 1 {
            let doubled = d * 2;
            sum += if doubled > 9 { doubled - 9 } else { doubled };
        } else {
            sum += d;
        }
    }
    sum
}

fn run_iban(raw: &str) -> ToolResult<ToolOutput> {
    let compact: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if compact.len() < 15 || compact.len() > 34 {
        return Err(ToolError::InvalidInput(format!(
            "IBAN length must be 15..=34 characters, got {}",
            compact.len()
        )));
    }
    let bytes = compact.as_bytes();
    if !bytes[0].is_ascii_alphabetic()
        || !bytes[1].is_ascii_alphabetic()
        || !bytes[2].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !bytes.iter().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(ToolError::InvalidInput(
            "IBAN must start with 2 country letters + 2 check digits followed by alphanumerics"
                .to_owned(),
        ));
    }

    let country = &compact[0..2];
    let check_digits = &compact[2..4];
    let bban = &compact[4..];
    let rearranged = format!("{bban}{country}{check_digits}");
    let mut remainder: u32 = 0;
    for ch in rearranged.chars() {
        if let Some(d) = ch.to_digit(10) {
            remainder = (remainder * 10 + d) % 97;
        } else if ch.is_ascii_uppercase() {
            let val = (ch as u32) - ('A' as u32) + 10;
            remainder = (remainder * 100 + val) % 97;
        }
    }
    let valid = remainder == 1;
    let formatted: String = compact
        .as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ");

    let structured = json!({
        "algorithm": "iban",
        "iban": compact,
        "formatted": formatted,
        "country_code": country,
        "check_digits": check_digits,
        "bban": bban,
        "length": compact.len(),
        "mod97_remainder": remainder,
        "valid": valid,
    });
    let pretty = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(pretty, structured))
}

fn run_hash_identify(raw: &str) -> ToolResult<ToolOutput> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(ToolError::InvalidInput(
            "provide a hash string to identify".to_owned(),
        ));
    }

    let mut candidates: Vec<&'static str> = Vec::new();
    let hex_body = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    let is_hex = !hex_body.is_empty() && hex_body.bytes().all(|b| b.is_ascii_hexdigit());

    if s.starts_with("$argon2id$") {
        candidates.push("Argon2id (PHC)");
    } else if s.starts_with("$argon2i$") {
        candidates.push("Argon2i (PHC)");
    } else if s.starts_with("$argon2d$") {
        candidates.push("Argon2d (PHC)");
    } else if s.starts_with("$2a$") || s.starts_with("$2b$") || s.starts_with("$2y$") {
        candidates.push("bcrypt");
    } else if s.starts_with("$scrypt$") || s.starts_with("scrypt:") {
        candidates.push("scrypt");
    } else if s.starts_with("$pbkdf2") || s.starts_with("pbkdf2:") {
        candidates.push("PBKDF2");
    } else if s.starts_with("$6$") {
        candidates.push("SHA-512 crypt (Unix)");
    } else if s.starts_with("$5$") {
        candidates.push("SHA-256 crypt (Unix)");
    } else if s.starts_with("$1$") {
        candidates.push("MD5 crypt (Unix)");
    } else if s.starts_with("sha256:") || s.starts_with("SHA256:") {
        candidates.push("SHA-256 (prefixed / SSH fingerprint)");
    } else if is_hex {
        match hex_body.len() {
            8 => candidates.extend(["CRC32", "Adler-32", "MurmurHash3 (32-bit)"]),
            16 => candidates.extend(["CRC64", "xxHash64", "SipHash-2-4"]),
            32 => candidates.extend(["MD5", "NTLM", "MD4", "RIPEMD-128"]),
            40 => candidates.extend(["SHA-1", "RIPEMD-160", "Git Commit SHA"]),
            56 => candidates.extend(["SHA-224", "SHA3-224"]),
            64 => candidates.extend([
                "SHA-256",
                "BLAKE3",
                "SHA3-256",
                "Keccak-256",
                "SM3",
                "BLAKE2s-256",
            ]),
            96 => candidates.extend(["SHA-384", "SHA3-384"]),
            128 => candidates.extend(["SHA-512", "SHA3-512", "BLAKE2b-512", "Whirlpool"]),
            _ => {}
        }
    }

    let bit_length = if is_hex {
        Some(hex_body.len() * 4)
    } else {
        None
    };

    let structured = json!({
        "input": s,
        "length": s.len(),
        "is_hex": is_hex,
        "bit_length": bit_length,
        "candidates": candidates,
    });
    let pretty = serde_json::to_string_pretty(&structured)
        .map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(pretty, structured))
}

/// Accepts an exact 32-byte key or 64-char hex-encoded 32-byte key directly (standard `b3sum --keyed`
/// compatibility), otherwise deterministically derives a 32-byte key and reports `derived = true`.
fn resolve_blake3_mac_key(raw: &str) -> ([u8; 32], bool) {
    if raw.len() == 32 {
        let mut k = [0u8; 32];
        k.copy_from_slice(raw.as_bytes());
        return (k, false);
    }
    if raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        if let Ok(decoded) = hex::decode(raw) {
            if decoded.len() == 32 {
                let mut k = [0u8; 32];
                k.copy_from_slice(&decoded);
                return (k, false);
            }
        }
    }
    (
        blake3::derive_key("ferkit-blake3-keyed-mac", raw.as_bytes()),
        true,
    )
}

fn compute_digest_streaming<D: Digest>(
    input: &ToolInput,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    let mut hasher = D::new();
    input.for_each_chunk(|chunk| {
        cancel.check()?;
        hasher.update(chunk);
        Ok(())
    })?;
    Ok(hex_bytes(&hasher.finalize()))
}

fn compute_hmac_streaming<D>(
    key: &[u8],
    input: &ToolInput,
    cancel: &CancellationToken,
) -> ToolResult<String>
where
    D: hmac::EagerHash,
{
    let mut mac = Hmac::<D>::new_from_slice(key)
        .map_err(|e| ToolError::Execution(format!("HMAC key init failed: {e}")))?;
    input.for_each_chunk(|chunk| {
        cancel.check()?;
        mac.update(chunk);
        Ok(())
    })?;
    Ok(hex_bytes(&mac.finalize().into_bytes()))
}

fn compute_hmac_blake2b_streaming(
    key: &[u8],
    input: &ToolInput,
    cancel: &CancellationToken,
) -> ToolResult<String> {
    let mut mac = SimpleHmac::<Blake2b512>::new_from_slice(key)
        .map_err(|e| ToolError::Execution(format!("HMAC key init failed: {e}")))?;
    input.for_each_chunk(|chunk| {
        cancel.check()?;
        mac.update(chunk);
        Ok(())
    })?;
    Ok(hex_bytes(&mac.finalize().into_bytes()))
}

pub(crate) fn hex_bytes(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

fn maybe_upper(s: String, upper: bool) -> String {
    if upper {
        s.to_ascii_uppercase()
    } else {
        s
    }
}

/// Generates UUID v4, UUID v7, ULID, and high-entropy random passwords/tokens.
pub struct IdGenTool;

impl Tool for IdGenTool {
    fn id(&self) -> &'static str {
        "id-gen"
    }

    fn name(&self) -> &'static str {
        "UUID / ULID / Secret Generator"
    }

    fn summary(&self) -> &'static str {
        "Generate UUID v4, time-ordered UUID v7, ULID, or cryptographic random secrets"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["uuid", "ulid", "secret"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "uuid", "uuidv4", "uuidv7", "ulid", "password", "secret", "random",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if Uuid::parse_str(s).is_ok() {
            Confidence::new(0.60)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "kind",
                "Generator Kind",
                "Identifier or secret format to generate",
                vec![
                    "uuid-v4",
                    "uuid-v7",
                    "ulid",
                    "nanoid",
                    "ksuid",
                    "snowflake",
                    "objectid",
                    "password",
                ],
                "uuid-v7",
            ),
            OptionSpec::int_opt(
                "count",
                "Count",
                "Number of items to generate",
                1,
                Some(1),
                Some(1000),
            ),
            OptionSpec::int_opt(
                "length",
                "Length",
                "Character length when `kind=password` (default 32) or `kind=nanoid` (default 21 when unchanged)",
                32,
                Some(8),
                Some(256),
            ),
        ]
    }

    fn execute(
        &self,
        _input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let kind = options.get_str("kind", "uuid-v7");
        let count = options.get_i64("count", 1).clamp(1, 1000) as usize;
        let length = options.get_i64("length", 32).clamp(8, 256) as usize;

        let mut items = Vec::with_capacity(count);
        let mut rng = rand::rng();
        const CHARSET: &[u8] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*()-_=+";
        const NANOID_ALPHABET: &[u8] =
            b"_-0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        const BASE62_ALPHABET: &[u8] =
            b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
        const TWITTER_EPOCH_MS: u64 = 1_288_834_974_657;
        const KSUID_EPOCH_SECS: u64 = 1_400_000_000;

        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let now_secs = now_ms / 1000;
        let random_worker: u64 = rng.random_range(0..1024);
        let oid_counter: u32 = rng.random_range(0..0x00FF_FFFF);
        let oid_rand: [u8; 5] = rng.random();

        for i in 0..count {
            if i.is_multiple_of(128) {
                cancel.check()?;
            }
            let val = match kind {
                "uuid-v4" => Uuid::new_v4().to_string(),
                "uuid-v7" => Uuid::now_v7().to_string(),
                "ulid" => Ulid::generate().to_string(),
                "nanoid" => {
                    let nano_len = if options.get_i64("length", 32) == 32 {
                        21
                    } else {
                        length
                    };
                    (0..nano_len)
                        .map(|_| {
                            let idx = rng.random_range(0..NANOID_ALPHABET.len());
                            NANOID_ALPHABET[idx] as char
                        })
                        .collect()
                }
                "ksuid" => {
                    let ts = now_secs.saturating_sub(KSUID_EPOCH_SECS) as u32;
                    let mut raw = [0u8; 20];
                    raw[0..4].copy_from_slice(&ts.to_be_bytes());
                    let mut payload = [0u8; 16];
                    rng.fill(&mut payload);
                    raw[4..20].copy_from_slice(&payload);
                    encode_fixed_base62(&raw, 27, BASE62_ALPHABET)
                }
                "snowflake" => {
                    let delta_ms = now_ms.saturating_sub(TWITTER_EPOCH_MS);
                    let seq = (i as u64) & 0xFFF;
                    let id = (delta_ms << 22) | (random_worker << 12) | seq;
                    id.to_string()
                }
                "objectid" => {
                    let mut raw = [0u8; 12];
                    raw[0..4].copy_from_slice(&(now_secs as u32).to_be_bytes());
                    raw[4..9].copy_from_slice(&oid_rand);
                    let c = oid_counter.wrapping_add(i as u32) & 0x00FF_FFFF;
                    raw[9] = ((c >> 16) & 0xFF) as u8;
                    raw[10] = ((c >> 8) & 0xFF) as u8;
                    raw[11] = (c & 0xFF) as u8;
                    hex::encode(raw)
                }
                "password" => (0..length)
                    .map(|_| {
                        let idx = rng.random_range(0..CHARSET.len());
                        CHARSET[idx] as char
                    })
                    .collect(),
                other => {
                    return Err(ToolError::InvalidOption {
                        key: "kind".to_owned(),
                        reason: format!("unsupported generator kind `{other}`"),
                    });
                }
            };
            items.push(val);
        }

        let text = items.join("\n");
        let structured = if items.len() == 1 {
            json!({ "kind": kind, "value": items[0] })
        } else {
            json!({ "kind": kind, "items": items })
        };
        Ok(ToolOutput::with_structured(text, structured))
    }
}

fn encode_fixed_base62(bytes: &[u8], width: usize, alphabet: &[u8]) -> String {
    let mut digits = vec![0u8; width];
    for &b in bytes {
        let mut carry = b as u32;
        for d in digits.iter_mut().rev() {
            carry += (*d as u32) << 8;
            *d = (carry % 62) as u8;
            carry /= 62;
        }
    }
    digits
        .into_iter()
        .map(|d| alphabet[d as usize] as char)
        .collect()
}
