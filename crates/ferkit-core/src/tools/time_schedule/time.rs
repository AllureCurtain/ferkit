//! Unix timestamp <-> ISO-8601 converter and Cron schedule previewer.

use std::str::FromStr;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use cron::Schedule;
use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Bidirectional Unix timestamp (seconds / ms / µs / ns) and RFC3339 / ISO-8601 converter.
pub struct TimestampTool;

impl Tool for TimestampTool {
    fn id(&self) -> &'static str {
        "timestamp"
    }

    fn name(&self) -> &'static str {
        "Unix Timestamp & ISO-8601"
    }

    fn summary(&self) -> &'static str {
        "Convert Unix seconds/ms/µs/ns to ISO-8601 across timezones and vice versa"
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
        &["ts", "epoch", "time"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "timestamp",
            "unix",
            "epoch",
            "iso8601",
            "rfc3339",
            "utc",
            "date",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        let digits = s.strip_prefix('-').unwrap_or(s);
        if matches!(digits.len(), 10 | 13 | 16 | 19) && digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(n) = s.parse::<i64>() {
                // Plausible range: 2000-01-01 to 2100-01-01
                let sec = match digits.len() {
                    10 => n,
                    13 => n / 1_000,
                    16 => n / 1_000_000,
                    19 => n / 1_000_000_000,
                    _ => 0,
                };
                if (946_684_800..=4_102_444_800).contains(&sec) {
                    return Confidence::new(0.86);
                }
            }
        }
        if DateTime::parse_from_rfc3339(s).is_ok() {
            return Confidence::new(0.82);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Convert one timestamp, a batch or two timestamps to compare",
                vec!["single", "batch", "difference"],
                "single",
            ),
            OptionSpec::int_opt(
                "tz_offset_hours",
                "Timezone Offset (Hours)",
                "Fixed UTC offset in hours (e.g. `8` for UTC+8, `-5` for EST, `5` + 30m for IST)",
                0,
                Some(-12),
                Some(14),
            ),
            OptionSpec::int_opt(
                "tz_offset_minutes",
                "Timezone Offset (Minutes)",
                "Additional offset minutes (e.g. `30` for UTC+5:30 or UTC-3:30)",
                0,
                Some(0),
                Some(59),
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("1734360000"))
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
        let mode = options.get_str("mode", "single");
        let structured = if mode == "single" {
            timestamp_value(trimmed, options)?
        } else {
            let mut values = Vec::new();
            for (i, line) in raw.lines().enumerate() {
                cancel.check()?;
                if line.trim().is_empty() {
                    continue;
                }
                values.push(
                    timestamp_value(line.trim(), options)
                        .map_err(|e| ToolError::InvalidInput(format!("Line {}: {e}", i + 1)))?,
                );
            }
            if mode == "difference" {
                let [start, end] = values.as_slice() else {
                    return Err(ToolError::InvalidInput(
                        "Expected two timestamps on separate lines".into(),
                    ));
                };
                let delta = end["unix_micros"].as_i64().unwrap_or_default() as i128
                    - start["unix_micros"].as_i64().unwrap_or_default() as i128;
                let nanos = match (start["unix_nanos"].as_i64(), end["unix_nanos"].as_i64()) {
                    (Some(a), Some(b)) => Some((b as i128 - a as i128).to_string()),
                    _ => None,
                };
                json!({"difference_seconds":delta as f64/1e6,"difference_micros":delta.to_string(),"difference_nanos":nanos,"start":start,"end":end})
            } else {
                json!(values)
            }
        };
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

fn timestamp_value(trimmed: &str, options: &ToolOptions) -> ToolResult<serde_json::Value> {
    let offset_hours = options.get_i64("tz_offset_hours", 0).clamp(-12, 14) as i32;
    let offset_mins = options.get_i64("tz_offset_minutes", 0).clamp(0, 59) as i32;
    let total_offset_secs = if offset_hours < 0 {
        offset_hours * 3600 - offset_mins * 60
    } else {
        offset_hours * 3600 + offset_mins * 60
    };
    let offset =
        FixedOffset::east_opt(total_offset_secs).ok_or_else(|| ToolError::InvalidOption {
            key: "tz_offset_hours".to_owned(),
            reason: format!("invalid UTC offset {offset_hours}h {offset_mins}m"),
        })?;

    let (dt_utc, detected_unit): (DateTime<Utc>, &str) =
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("now") {
            (Utc::now(), "now")
        } else if let Some(ft_raw) = trimmed
            .strip_prefix("filetime:")
            .or_else(|| trimmed.strip_prefix("FILETIME:"))
        {
            let ticks: i64 = ft_raw.trim().parse().map_err(|e| {
                ToolError::InvalidInput(format!("invalid Windows FILETIME ticks: {e}"))
            })?;
            const EPOCH_DIFF_SECS: i64 = 11_644_473_600;
            let unix_secs = ticks.div_euclid(10_000_000) - EPOCH_DIFF_SECS;
            let rem_100ns = ticks.rem_euclid(10_000_000) as u32;
            let dt = Utc
                .timestamp_opt(unix_secs, rem_100ns * 100)
                .single()
                .ok_or_else(|| {
                    ToolError::InvalidInput(format!("out-of-range Windows FILETIME `{ticks}`"))
                })?;
            (dt, "windows-filetime")
        } else if let Ok(num) = trimmed.parse::<i64>() {
            let abs_digits = trimmed
                .strip_prefix('-')
                .or_else(|| trimmed.strip_prefix('+'))
                .unwrap_or(trimmed)
                .len();
            if abs_digits >= 18 {
                let dt = Utc.timestamp_nanos(num);
                (dt, "nanoseconds")
            } else if abs_digits >= 15 {
                let dt = Utc.timestamp_micros(num).single().ok_or_else(|| {
                    ToolError::InvalidInput(format!("out-of-range microsecond timestamp `{num}`"))
                })?;
                (dt, "microseconds")
            } else if abs_digits >= 12 {
                let dt = Utc.timestamp_millis_opt(num).single().ok_or_else(|| {
                    ToolError::InvalidInput(format!("out-of-range millisecond timestamp `{num}`"))
                })?;
                (dt, "milliseconds")
            } else {
                let dt = Utc.timestamp_opt(num, 0).single().ok_or_else(|| {
                    ToolError::InvalidInput(format!("out-of-range second timestamp `{num}`"))
                })?;
                (dt, "seconds")
            }
        } else {
            let dt = DateTime::parse_from_rfc3339(trimmed)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|e| {
                    ToolError::InvalidInput(format!(
                    "expected Unix epoch integer, `filetime:<ticks>`, RFC3339 date, or `now` ({e})"
                ))
                })?;
            (dt, "rfc3339")
        };

    let dt_offset = dt_utc.with_timezone(&offset);
    // Windows FILETIME: 100-nanosecond intervals since 1601-01-01T00:00:00Z
    let windows_filetime = (dt_utc.timestamp() + 11_644_473_600)
        .checked_mul(10_000_000)
        .and_then(|s| s.checked_add((dt_utc.timestamp_subsec_nanos() / 100) as i64));

    let structured = json!({
        "detected_unit": detected_unit,
        "unix_seconds": dt_utc.timestamp(),
        "unix_millis": dt_utc.timestamp_millis(),
        "unix_micros": dt_utc.timestamp_micros(),
        "unix_nanos": dt_utc.timestamp_nanos_opt(),
        "windows_filetime": windows_filetime,
        "iso8601_utc": dt_utc.to_rfc3339(),
        "iso8601_offset": dt_offset.to_rfc3339(),
        "tz_offset_hours": offset_hours,
        "tz_offset_minutes": offset_mins,
    });
    Ok(structured)
}

/// Parses 5-field standard Unix crontab (`0/7=Sun, 1=Mon..6=Sat`) and 6/7-field Quartz Cron
/// expressions and previews upcoming UTC trigger timestamps.
pub struct CronExplainTool;

impl Tool for CronExplainTool {
    fn id(&self) -> &'static str {
        "cron-explain"
    }

    fn name(&self) -> &'static str {
        "Cron Schedule Previewer"
    }

    fn summary(&self) -> &'static str {
        "Validate 5-field Unix crontab or 6/7-field Cron expressions and preview upcoming triggers"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TimeSchedule
    }

    fn is_deterministic(&self) -> bool {
        false
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["cron"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &["cron", "crontab", "schedule", "timer", "interval"]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let s = sample.trim();
        if s.contains('\n') {
            return Confidence::NONE;
        }
        let fields: Vec<&str> = s.split_whitespace().collect();
        if matches!(fields.len(), 5..=7)
            && fields.iter().all(|f| {
                f.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || matches!(b, b'*' | b'/' | b'-' | b',' | b'?')
                })
            })
            && normalize_cron(s)
                .and_then(|norm| Schedule::from_str(&norm).ok())
                .is_some()
        {
            Confidence::new(0.88)
        } else {
            Confidence::NONE
        }
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text_opt(
                "base_time",
                "Base Time",
                "RFC 3339 time for upcoming runs, blank uses the current time",
                "",
            ),
            OptionSpec::int_opt(
                "count",
                "Upcoming Runs",
                "Number of upcoming trigger timestamps to compute",
                10,
                Some(1),
                Some(50),
            ),
        ]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("*/15 * * * *"))
    }

    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        let raw = input.try_borrow_text()?;
        let expr = raw.trim();
        let normalized = normalize_cron(expr).ok_or_else(|| {
            ToolError::InvalidInput(
                "expected a 5-field (standard Unix crontab), 6-field (with seconds), or 7-field Cron expression".to_owned(),
            )
        })?;

        let schedule = Schedule::from_str(&normalized).map_err(|e| {
            ToolError::InvalidInput(format!("invalid Cron expression `{expr}`: {e}"))
        })?;

        let count = options.get_i64("count", 10).clamp(1, 50) as usize;
        let base = match options.get_str("base_time", "").trim() {
            "" => Utc::now(),
            text => DateTime::parse_from_rfc3339(text)
                .map_err(|e| ToolError::InvalidInput(e.to_string()))?
                .with_timezone(&Utc),
        };
        let upcoming: Vec<String> = schedule
            .after(&base)
            .take(count)
            .map(|dt| dt.to_rfc3339())
            .collect();

        let dialect = if expr.split_whitespace().count() == 5 {
            "unix-5-field"
        } else {
            "quartz-6-7-field"
        };

        let structured = json!({
            "expression": expr,
            "dialect": dialect,
            "normalized_expression": normalized,
            "upcoming_utc": upcoming,
        });
        let pretty = serde_json::to_string_pretty(&structured)
            .map_err(|e| ToolError::Execution(e.to_string()))?;
        Ok(ToolOutput::with_structured(pretty, structured))
    }
}

/// Normalizes standard 5-field Unix crontab (`min hour dom mon dow`, where `0/7=Sun, 1=Mon..6=Sat`),
/// common `@macro` shorthands (`@hourly`, `@daily`, `@midnight`, `@weekly`, `@monthly`, `@yearly`, `@annually`),
/// and 6/7-field Quartz Cron expressions into `cron` crate's format.
fn normalize_cron(expr: &str) -> Option<String> {
    let expanded = match expr.trim().to_ascii_lowercase().as_str() {
        "@hourly" => "0 * * * *",
        "@daily" | "@midnight" => "0 0 * * *",
        "@weekly" => "0 0 * * 0",
        "@monthly" => "0 0 1 * *",
        "@yearly" | "@annually" => "0 0 1 1 *",
        _ => expr,
    };
    let fields: Vec<&str> = expanded.split_whitespace().collect();
    match fields.len() {
        5 => {
            let dow_quartz = translate_unix_dow_field(fields[4]);
            Some(format!(
                "0 {} {} {} {} {}",
                fields[0], fields[1], fields[2], fields[3], dow_quartz
            ))
        }
        6 | 7 => Some(fields.join(" ")),
        _ => None,
    }
}

/// Converts a Unix day-of-week field (`0=Sun, 1=Mon..6=Sat, 7=Sun`) to `cron` crate's Quartz
/// numbering (`1=Sun, 2=Mon..7=Sat`), preserving names (`MON-FRI`), wildcards (`*`, `*/2`),
/// lists, ranges, steps, and wrap-around ranges (`5-0`, `5-7`).
fn translate_unix_dow_field(field: &str) -> String {
    let mut parts = Vec::new();
    for item in field.split(',') {
        parts.push(translate_unix_dow_item(item));
    }
    parts.join(",")
}

fn translate_unix_dow_item(item: &str) -> String {
    let (base, step_opt) = match item.split_once('/') {
        Some((b, s)) => (b, Some(s)),
        None => (item, None),
    };

    if base == "*" || base == "?" {
        return item.to_owned();
    }

    if let Some((start_s, end_s)) = base.split_once('-') {
        let Ok(start) = start_s.parse::<u8>() else {
            return item.to_owned();
        };
        let Ok(end) = end_s.parse::<u8>() else {
            return item.to_owned();
        };
        if start > 7 || end > 7 {
            return item.to_owned();
        }
        let step: usize = match step_opt {
            Some(s) => match s.parse::<usize>() {
                Ok(n) if n > 0 => n,
                _ => return item.to_owned(),
            },
            None => 1,
        };

        let mut unix_days: Vec<u8> = Vec::new();
        if start <= end {
            for d in (start..=end).step_by(step) {
                unix_days.push(d % 7);
            }
        } else {
            // Wrap-around e.g. `5-0` (Fri, Sat, Sun) or `6-1` (Sat, Sun, Mon)
            let norm_start = start % 7;
            let norm_end = end % 7;
            let mut seq = Vec::new();
            for d in norm_start..=6 {
                seq.push(d);
            }
            for d in 0..=norm_end {
                seq.push(d);
            }
            for d in seq.into_iter().step_by(step) {
                unix_days.push(d);
            }
        }

        let mut quartz: Vec<u8> = unix_days.into_iter().map(|d| d + 1).collect();
        quartz.sort_unstable();
        quartz.dedup();
        return format_quartz_day_set(&quartz);
    }

    if let Ok(single) = base.parse::<u8>() {
        if single <= 7 {
            let mapped = (single % 7) + 1;
            return match step_opt {
                Some(s) => format!("{mapped}/{s}"),
                None => mapped.to_string(),
            };
        }
    }

    item.to_owned()
}

fn format_quartz_day_set(days: &[u8]) -> String {
    if days.is_empty() {
        return "*".to_owned();
    }
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < days.len() {
        let start = days[i];
        let mut end = start;
        while i + 1 < days.len() && days[i + 1] == end + 1 {
            i += 1;
            end = days[i];
        }
        if start == end {
            ranges.push(start.to_string());
        } else {
            ranges.push(format!("{start}-{end}"));
        }
        i += 1;
    }
    ranges.join(",")
}
