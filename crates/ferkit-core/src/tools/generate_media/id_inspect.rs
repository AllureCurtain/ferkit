//! Distributed Identifier Inspector (`id-inspect`):
//! Decodes UUID (v1-v7), ULID, MongoDB ObjectId (24-hex), and 64-bit Snowflake IDs.

use chrono::{DateTime, TimeZone, Utc};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Inspects UUID (v1-v7), ULID, MongoDB ObjectId, or 64-bit Snowflake IDs to extract embedded
/// timestamps, version/variant metadata, worker/machine IDs, and sequence numbers.
pub struct IdInspectTool;

impl Tool for IdInspectTool {
    fn id(&self) -> &'static str {
        "id-inspect"
    }

    fn name(&self) -> &'static str {
        "UUID / ULID / ObjectId / Snowflake Inspector"
    }

    fn summary(&self) -> &'static str {
        "Decode UUID (v1-v7), ULID, MongoDB ObjectId, or 64-bit Snowflake IDs and extract timestamps & components"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Generator
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["uuid-inspect", "ulid-decode", "objectid", "snowflake"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "uuid",
            "ulid",
            "objectid",
            "mongodb",
            "snowflake",
            "twitter",
            "discord",
            "inspect",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "snowflake_epoch",
            "Snowflake Epoch",
            "Reference epoch for 64-bit Snowflake timestamps",
            vec!["twitter", "discord", "instagram", "unix"],
            "twitter",
        )]
    }

    fn detect(&self, input: &str) -> Confidence {
        let t = input.trim();
        if t.contains('\n') || t.is_empty() {
            return Confidence::NONE;
        }
        if uuid::Uuid::parse_str(t).is_ok() {
            return Confidence::new(0.84);
        }
        if t.len() == 26 && decode_ulid_bytes(t).is_ok() {
            return Confidence::new(0.84);
        }
        if t.len() == 24 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Confidence::new(0.72);
        }
        Confidence::NONE
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("01941f2e-7b20-7a4b-9e6c-4a3b2c1d0e9f"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_to_text()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput(
                "provide a UUID, ULID, 24-hex ObjectId, or numeric Snowflake ID".to_owned(),
            ));
        }

        let epoch_name = options.get_str("snowflake_epoch", "twitter");

        // 1. UUID
        if let Ok(u) = uuid::Uuid::parse_str(trimmed) {
            return Ok(inspect_uuid(u));
        }

        // 2. ULID (26 chars Crockford Base32)
        if trimmed.len() == 26 {
            if let Ok(bytes) = decode_ulid_bytes(trimmed) {
                return Ok(inspect_ulid(trimmed, bytes));
            }
        }

        // 3. MongoDB ObjectId (24 hex chars)
        if trimmed.len() == 24 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            let bytes = hex::decode(trimmed)
                .map_err(|e| ToolError::InvalidInput(format!("invalid ObjectId hex: {e}")))?;
            return Ok(inspect_objectid(trimmed, &bytes));
        }

        // 4. Snowflake (64-bit unsigned decimal integer)
        if trimmed.len() >= 15 && trimmed.len() <= 20 && trimmed.bytes().all(|b| b.is_ascii_digit())
        {
            if let Ok(val) = trimmed.parse::<u64>() {
                return Ok(inspect_snowflake(val, epoch_name));
            }
        }

        Err(ToolError::InvalidInput(format!(
            "unrecognized identifier `{trimmed}` (expected UUID, 26-char ULID, 24-hex MongoDB ObjectId, or 64-bit Snowflake integer)"
        )))
    }
}

fn inspect_uuid(u: uuid::Uuid) -> ToolOutput {
    let bytes = *u.as_bytes();
    let version = (bytes[6] >> 4) & 0x0f;
    let variant = match bytes[8] >> 6 {
        0 | 1 => "NCS (RFC 4122 legacy)",
        2 => "RFC 4122 / RFC 9562",
        3 if (bytes[8] >> 5) == 6 => "Microsoft GUID",
        _ => "Future reserved",
    };

    let mut ts_iso: Option<String> = None;
    let mut ts_ms: Option<i64> = None;
    let mut extra_note = String::new();

    match version {
        7 => {
            let ms = ((u64::from(bytes[0])) << 40)
                | ((u64::from(bytes[1])) << 32)
                | ((u64::from(bytes[2])) << 24)
                | ((u64::from(bytes[3])) << 16)
                | ((u64::from(bytes[4])) << 8)
                | u64::from(bytes[5]);
            ts_ms = Some(ms as i64);
            ts_iso = DateTime::from_timestamp_millis(ms as i64).map(|dt| dt.to_rfc3339());
            extra_note = "Unix-epoch millisecond sortable UUIDv7".to_owned();
        }
        1 => {
            // 100ns ticks since 1582-10-15T00:00:00Z
            let time_low = u64::from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
            let time_mid = u64::from(u16::from_be_bytes([bytes[4], bytes[5]]));
            let time_hi = u64::from(u16::from_be_bytes([bytes[6] & 0x0f, bytes[7]]));
            let ticks = (time_hi << 48) | (time_mid << 32) | time_low;
            const GREGORIAN_OFFSET_100NS: u64 = 122_192_928_000_000_000;
            if let Some(unix_100ns) = ticks.checked_sub(GREGORIAN_OFFSET_100NS) {
                let secs = (unix_100ns / 10_000_000) as i64;
                let nsecs = ((unix_100ns % 10_000_000) * 100) as u32;
                ts_ms = Some(secs * 1000 + i64::from(nsecs / 1_000_000));
                ts_iso = Utc
                    .timestamp_opt(secs, nsecs)
                    .single()
                    .map(|dt| dt.to_rfc3339());
            }
            let node = format!(
                "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
            );
            extra_note = format!("UUIDv1 Gregorian timestamp | node MAC: {node}");
        }
        6 => {
            let time_hi_mid = ((u64::from(bytes[0])) << 40)
                | ((u64::from(bytes[1])) << 32)
                | ((u64::from(bytes[2])) << 24)
                | ((u64::from(bytes[3])) << 16)
                | ((u64::from(bytes[4])) << 8)
                | u64::from(bytes[5]);
            let time_low = u64::from(u16::from_be_bytes([bytes[6] & 0x0f, bytes[7]]));
            let ticks = (time_hi_mid << 12) | time_low;
            const GREGORIAN_OFFSET_100NS: u64 = 122_192_928_000_000_000;
            if let Some(unix_100ns) = ticks.checked_sub(GREGORIAN_OFFSET_100NS) {
                let secs = (unix_100ns / 10_000_000) as i64;
                let nsecs = ((unix_100ns % 10_000_000) * 100) as u32;
                ts_ms = Some(secs * 1000 + i64::from(nsecs / 1_000_000));
                ts_iso = Utc
                    .timestamp_opt(secs, nsecs)
                    .single()
                    .map(|dt| dt.to_rfc3339());
            }
            extra_note = "UUIDv6 reordered Gregorian time".to_owned();
        }
        4 => extra_note = "Random UUIDv4 (122 random bits)".to_owned(),
        3 => extra_note = "MD5 namespace-hashed UUIDv3".to_owned(),
        5 => extra_note = "SHA-1 namespace-hashed UUIDv5".to_owned(),
        _ => {}
    }

    let u128_val = u.as_u128();
    let structured = json!({
        "kind": "uuid",
        "canonical": u.hyphenated().to_string(),
        "simple": u.simple().to_string(),
        "urn": u.urn().to_string(),
        "version": version,
        "variant": variant,
        "timestamp_utc": ts_iso,
        "timestamp_ms": ts_ms,
        "integer_u128": u128_val.to_string(),
        "note": extra_note,
    });
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    ToolOutput::with_structured(text, structured)
}

fn decode_ulid_bytes(s: &str) -> Result<[u8; 16], ()> {
    if s.len() != 26 {
        return Err(());
    }
    let mut val: u128 = 0;
    for (idx, ch) in s.bytes().enumerate() {
        let up = match ch.to_ascii_uppercase() {
            b'I' | b'L' => b'1',
            b'O' => b'0',
            other => other,
        };
        let digit = CROCKFORD_ALPHABET.iter().position(|&c| c == up).ok_or(())? as u128;
        if idx == 0 && digit > 7 {
            return Err(());
        }
        val = (val << 5) | digit;
    }
    Ok(val.to_be_bytes())
}

fn inspect_ulid(raw: &str, bytes: [u8; 16]) -> ToolOutput {
    let ts_ms = ((u64::from(bytes[0])) << 40)
        | ((u64::from(bytes[1])) << 32)
        | ((u64::from(bytes[2])) << 24)
        | ((u64::from(bytes[3])) << 16)
        | ((u64::from(bytes[4])) << 8)
        | u64::from(bytes[5]);
    let ts_iso = DateTime::from_timestamp_millis(ts_ms as i64).map(|dt| dt.to_rfc3339());
    let random_hex = hex::encode(&bytes[6..]);
    let as_uuid = uuid::Uuid::from_bytes(bytes).to_string();

    let structured = json!({
        "kind": "ulid",
        "ulid": raw.to_ascii_uppercase(),
        "timestamp_utc": ts_iso,
        "timestamp_ms": ts_ms,
        "randomness_hex": random_hex,
        "as_uuid": as_uuid,
    });
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    ToolOutput::with_structured(text, structured)
}

fn inspect_objectid(raw: &str, bytes: &[u8]) -> ToolOutput {
    let ts_secs = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let ts_iso = Utc
        .timestamp_opt(i64::from(ts_secs), 0)
        .single()
        .map(|dt| dt.to_rfc3339());
    let random_5 = hex::encode(&bytes[4..9]);
    let counter =
        ((u32::from(bytes[9])) << 16) | ((u32::from(bytes[10])) << 8) | u32::from(bytes[11]);

    let structured = json!({
        "kind": "mongodb_objectid",
        "object_id": raw.to_ascii_lowercase(),
        "timestamp_utc": ts_iso,
        "timestamp_unix": ts_secs,
        "random_process_hex": random_5,
        "counter": counter,
    });
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    ToolOutput::with_structured(text, structured)
}

fn inspect_snowflake(id: u64, epoch_name: &str) -> ToolOutput {
    let (epoch_ms, label): (u64, &str) = match epoch_name {
        "discord" => (1_420_070_400_000, "Discord (2015-01-01)"),
        "instagram" => (1_314_220_021_721, "Instagram (2011-08-24)"),
        "unix" => (0, "Unix Epoch (1970-01-01)"),
        _ => (1_288_834_974_657, "Twitter / X (2010-11-04)"),
    };

    let delta_ms = id >> 22;
    let unix_ms = epoch_ms.saturating_add(delta_ms);
    let ts_iso = DateTime::from_timestamp_millis(unix_ms as i64).map(|dt| dt.to_rfc3339());
    let datacenter_id = (id >> 17) & 0x1f;
    let worker_id = (id >> 12) & 0x1f;
    let sequence = id & 0x0fff;

    let structured = json!({
        "kind": "snowflake",
        "id": id.to_string(),
        "hex": format!("0x{id:016x}"),
        "epoch": label,
        "epoch_ms": epoch_ms,
        "timestamp_utc": ts_iso,
        "timestamp_ms": unix_ms,
        "datacenter_id": datacenter_id,
        "worker_id": worker_id,
        "combined_node_id": (id >> 12) & 0x3ff,
        "sequence": sequence,
    });
    let text = serde_json::to_string_pretty(&structured).unwrap_or_default();
    ToolOutput::with_structured(text, structured)
}
