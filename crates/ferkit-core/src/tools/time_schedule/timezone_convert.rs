//! World Clock & IANA Timezone / DST Converter (`timezone-convert`).

use chrono::{DateTime, NaiveDateTime, Offset, TimeZone, Utc};
use chrono_tz::{OffsetName, Tz};
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

const DEFAULT_ZONES: &str = "UTC, Asia/Shanghai, Asia/Tokyo, Asia/Seoul, Asia/Singapore, Europe/London, Europe/Berlin, America/New_York, America/Los_Angeles, Australia/Sydney";

/// Converts timestamps (`now`, Unix epoch s/ms, RFC 3339, or local `YYYY-MM-DD HH:MM:SS`)
/// across IANA timezones with accurate DST offset information.
pub struct TimezoneConvertTool;

impl Tool for TimezoneConvertTool {
    fn id(&self) -> &'static str {
        "timezone-convert"
    }

    fn name(&self) -> &'static str {
        "Timezone & World Clock"
    }

    fn summary(&self) -> &'static str {
        "Convert timestamps across IANA timezones with automatic DST offsets and a world clock matrix"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TimeSchedule
    }

    fn accepts_empty_input(&self) -> bool {
        true
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["tz", "world-clock", "iana-tz"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "timezone", "tz", "iana", "dst", "utc", "world", "clock", "time", "meeting", "zone",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "source_tz",
                "Source Timezone",
                "IANA timezone assumed when input has no explicit offset (e.g. UTC, Asia/Shanghai, America/New_York)",
                "UTC",
            ),
            OptionSpec::text_opt(
                "target_zones",
                "Target Timezones",
                "Comma-separated IANA timezone names to display",
                DEFAULT_ZONES,
            )
            .as_wide(),
        ]
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("2026-07-15 14:30:00"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();

        let source_tz_name = options.get_str("source_tz", "UTC").trim();
        let source_tz: Tz =
            parse_tz_alias(source_tz_name).ok_or_else(|| ToolError::InvalidOption {
                key: "source_tz".to_owned(),
                reason: format!("unknown IANA source timezone `{source_tz_name}`"),
            })?;

        let dt_utc = parse_instant(trimmed, source_tz)?;
        let zones_raw = options.get_str("target_zones", DEFAULT_ZONES);
        let mut target_tzs: Vec<Tz> = Vec::new();
        for z in zones_raw
            .split([',', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let tz = parse_tz_alias(z).ok_or_else(|| ToolError::InvalidOption {
                key: "target_zones".to_owned(),
                reason: format!("unknown IANA target timezone `{z}`"),
            })?;
            target_tzs.push(tz);
        }
        if target_tzs.is_empty() {
            target_tzs.push(chrono_tz::UTC);
        }

        let mut rows = Vec::with_capacity(target_tzs.len());
        let mut lines = vec![
            format!(
                "UTC Instant: {}  (Unix: {})",
                dt_utc.to_rfc3339(),
                dt_utc.timestamp()
            ),
            "-".repeat(84),
            format!(
                "{:<22} {:<21} {:<8} {:<7} {}",
                "IANA Timezone", "Local Date & Time", "Offset", "Abbr", "RFC 3339"
            ),
            "-".repeat(84),
        ];

        for tz in target_tzs {
            cancel.check()?;
            let zoned = dt_utc.with_timezone(&tz);
            let offset_secs = zoned.offset().fix().local_minus_utc();
            let sign = if offset_secs >= 0 { '+' } else { '-' };
            let abs = offset_secs.unsigned_abs();
            let oh = abs / 3600;
            let om = (abs % 3600) / 60;
            let offset_str = format!("{sign}{oh:02}:{om:02}");
            let abbr = zoned.offset().abbreviation().unwrap_or("");
            let local_fmt = zoned.format("%Y-%m-%d %H:%M:%S").to_string();
            let rfc = zoned.to_rfc3339();

            lines.push(format!(
                "{:<22} {:<21} {:<8} {:<7} {}",
                tz.name(),
                local_fmt,
                offset_str,
                abbr,
                rfc
            ));
            rows.push(json!({
                "timezone": tz.name(),
                "local": local_fmt,
                "offset": offset_str,
                "offset_seconds": offset_secs,
                "abbreviation": abbr,
                "rfc3339": rfc,
                "weekday": zoned.format("%A").to_string(),
            }));
        }

        let structured = json!({
            "utc": dt_utc.to_rfc3339(),
            "unix_seconds": dt_utc.timestamp(),
            "zones": rows,
        });
        Ok(ToolOutput::with_structured(lines.join("\n"), structured))
    }
}

fn parse_tz_alias(name: &str) -> Option<Tz> {
    if let Ok(tz) = name.parse::<Tz>() {
        return Some(tz);
    }
    match name.to_ascii_uppercase().as_str() {
        "UTC" | "GMT" | "Z" => Some(chrono_tz::UTC),
        "CST" | "BEIJING" | "SHANGHAI" | "CHINA" => Some(chrono_tz::Asia::Shanghai),
        "JST" | "TOKYO" => Some(chrono_tz::Asia::Tokyo),
        "KST" | "SEOUL" => Some(chrono_tz::Asia::Seoul),
        "SGT" | "SINGAPORE" => Some(chrono_tz::Asia::Singapore),
        "IST" | "INDIA" => Some(chrono_tz::Asia::Kolkata),
        "EST" | "EDT" | "NYC" | "NEW_YORK" => Some(chrono_tz::America::New_York),
        "PST" | "PDT" | "LA" | "SF" => Some(chrono_tz::America::Los_Angeles),
        "CET" | "CEST" | "BERLIN" => Some(chrono_tz::Europe::Berlin),
        "BST" | "LONDON" => Some(chrono_tz::Europe::London),
        "AEST" | "SYDNEY" => Some(chrono_tz::Australia::Sydney),
        _ => None,
    }
}

fn parse_instant(raw: &str, source_tz: Tz) -> ToolResult<DateTime<Utc>> {
    if raw.is_empty() || raw.eq_ignore_ascii_case("now") {
        return Ok(Utc::now());
    }
    if let Ok(n) = raw.parse::<i64>() {
        if n.abs() >= 100_000_000_000 {
            return DateTime::from_timestamp_millis(n)
                .ok_or_else(|| ToolError::InvalidInput("timestamp out of range".into()));
        }
        return DateTime::from_timestamp(n, 0)
            .ok_or_else(|| ToolError::InvalidInput("timestamp out of range".into()));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return Ok(dt.with_timezone(&Utc));
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(raw) {
        return Ok(dt.with_timezone(&Utc));
    }
    let fmts = [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
        "%Y-%m-%d",
    ];
    for fmt in fmts {
        if let Ok(naive) = NaiveDateTime::parse_from_str(raw, fmt) {
            return source_tz
                .from_local_datetime(&naive)
                .earliest()
                .map(|dt| dt.with_timezone(&Utc))
                .ok_or_else(|| {
                    ToolError::InvalidInput("ambiguous or non-existent local time".into())
                });
        }
    }
    if let Ok(date) = chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        let naive = date.and_hms_opt(0, 0, 0).expect("valid midnight");
        return source_tz
            .from_local_datetime(&naive)
            .earliest()
            .map(|dt| dt.with_timezone(&Utc))
            .ok_or_else(|| ToolError::InvalidInput("invalid local date".into()));
    }
    Err(ToolError::InvalidInput(format!(
        "could not parse `{raw}` as now, Unix epoch, RFC 3339, or YYYY-MM-DD HH:MM:SS"
    )))
}
