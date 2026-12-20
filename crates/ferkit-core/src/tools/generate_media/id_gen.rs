//! UUID v4/v7, ULID, and high-entropy random secret generator (`id-gen`).

use rand::Rng;
use serde_json::json;
use ulid::Ulid;
use uuid::Uuid;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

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

    fn is_deterministic(&self) -> bool {
        false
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
