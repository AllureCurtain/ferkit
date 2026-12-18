//! iCalendar (`.ics`) Parser, RFC 5545 `RRULE` Expander & `.ics` Generator (`ical-tool`).

use std::collections::BTreeMap;

use chrono::{Datelike, Days, NaiveDate, Utc, Weekday};
use serde_json::{json, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput};

/// Parses `.ics` iCalendar files into JSON, expands RFC 5545 `RRULE` recurrence rules into
/// upcoming occurrence dates, or builds a valid `.ics` event file.
pub struct IcalTool;

impl Tool for IcalTool {
    fn id(&self) -> &'static str {
        "ical-tool"
    }

    fn name(&self) -> &'static str {
        "iCalendar (.ics) & RRULE Tool"
    }

    fn summary(&self) -> &'static str {
        "Parse .ics calendar files, expand RFC 5545 RRULE schedules, or generate valid .ics events"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TimeSchedule
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["ics", "rrule", "calendar"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "ical",
            "ics",
            "rrule",
            "calendar",
            "event",
            "rfc5545",
            "schedule",
            "recurrence",
        ]
    }

    fn detect(&self, sample: &str) -> Confidence {
        let t = sample.trim();
        if t.contains("BEGIN:VCALENDAR") || t.contains("BEGIN:VEVENT") {
            return Confidence::new(0.97);
        }
        if t.to_ascii_uppercase().starts_with("RRULE:")
            || t.to_ascii_uppercase().starts_with("FREQ=")
        {
            return Confidence::new(0.90);
        }
        Confidence::NONE
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![
            OptionSpec::select_opt(
                "mode",
                "Mode",
                "Auto-detect or choose .ics parsing, RRULE expansion, or .ics generation",
                vec!["auto", "parse-ics", "expand-rrule", "generate-ics"],
                "auto",
            ),
            OptionSpec::int_opt(
                "occurrences",
                "Occurrences",
                "Number of upcoming dates to generate when expanding an RRULE",
                10,
                Some(1),
                Some(100),
            ),
            OptionSpec::text_opt(
                "start_date",
                "Start Date (YYYY-MM-DD)",
                "Optional start date for RRULE expansion (defaults to today UTC)",
                "",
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
        let raw = input.try_borrow_text()?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput("input is empty".to_owned()));
        }

        let mode = options.get_str("mode", "auto");
        let resolved = match mode {
            "auto" => {
                if trimmed.contains("BEGIN:VCALENDAR") || trimmed.contains("BEGIN:VEVENT") {
                    "parse-ics"
                } else if trimmed.to_ascii_uppercase().contains("FREQ=") {
                    "expand-rrule"
                } else {
                    "generate-ics"
                }
            }
            m => m,
        };

        match resolved {
            "parse-ics" => parse_ics(trimmed),
            "expand-rrule" => {
                let count = options.get_i64("occurrences", 10).clamp(1, 100) as usize;
                let start_str = options.get_str("start_date", "").trim();
                expand_rrule(trimmed, start_str, count, cancel)
            }
            "generate-ics" => generate_ics(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn unfold_ics(raw: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in raw.replace("\r\n", "\n").lines() {
        if let Some(cont) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(cont);
            }
        } else if !line.trim().is_empty() {
            lines.push(line.to_owned());
        }
    }
    lines
}

fn parse_ics(raw: &str) -> ToolResult<ToolOutput> {
    let lines = unfold_ics(raw);
    let mut events = Vec::new();
    let mut current: Option<serde_json::Map<String, Value>> = None;
    let mut attendees: Vec<String> = Vec::new();

    for line in lines {
        if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
            current = Some(serde_json::Map::new());
            attendees.clear();
            continue;
        }
        if line.eq_ignore_ascii_case("END:VEVENT") {
            if let Some(mut ev) = current.take() {
                if !attendees.is_empty() {
                    ev.insert("attendees".into(), json!(attendees));
                }
                events.push(Value::Object(ev));
            }
            continue;
        }
        if let Some(ref mut ev) = current {
            if let Some((lhs, val)) = line.split_once(':') {
                let prop = lhs.split(';').next().unwrap_or(lhs).to_ascii_uppercase();
                let unescaped = val
                    .replace("\\n", "\n")
                    .replace("\\,", ",")
                    .replace("\\;", ";");
                if prop == "ATTENDEE" {
                    attendees.push(unescaped);
                } else {
                    ev.insert(prop.to_ascii_lowercase(), Value::String(unescaped));
                }
            }
        }
    }

    if events.is_empty() {
        return Err(ToolError::InvalidInput(
            "no VEVENT blocks found in iCalendar input".into(),
        ));
    }

    let payload = json!({
        "event_count": events.len(),
        "events": events,
    });
    let text =
        serde_json::to_string_pretty(&payload).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, payload))
}

fn expand_rrule(
    raw: &str,
    start_str: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let rule_line = raw
        .lines()
        .find(|l| l.to_ascii_uppercase().contains("FREQ="))
        .unwrap_or(raw)
        .trim();
    let rule_body = rule_line
        .strip_prefix("RRULE:")
        .or_else(|| rule_line.strip_prefix("rrule:"))
        .unwrap_or(rule_line);

    let mut params = BTreeMap::new();
    for part in rule_body.split(';').filter(|p| !p.trim().is_empty()) {
        if let Some((k, v)) = part.split_once('=') {
            params.insert(k.trim().to_ascii_uppercase(), v.trim().to_ascii_uppercase());
        }
    }

    let freq = params
        .get("FREQ")
        .ok_or_else(|| ToolError::InvalidInput("missing required FREQ= in RRULE".into()))?
        .as_str();
    let interval: u64 = params
        .get("INTERVAL")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let max_count: usize = params
        .get("COUNT")
        .and_then(|v| v.parse().ok())
        .map(|c: usize| c.min(limit))
        .unwrap_or(limit);

    let byday: Vec<Weekday> = params
        .get("BYDAY")
        .map(|v| {
            v.split(',')
                .filter_map(|tok| match tok.trim() {
                    "MO" => Some(Weekday::Mon),
                    "TU" => Some(Weekday::Tue),
                    "WE" => Some(Weekday::Wed),
                    "TH" => Some(Weekday::Thu),
                    "FR" => Some(Weekday::Fri),
                    "SA" => Some(Weekday::Sat),
                    "SU" => Some(Weekday::Sun),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();

    let start = if start_str.is_empty() {
        Utc::now().date_naive()
    } else {
        NaiveDate::parse_from_str(start_str, "%Y-%m-%d").map_err(|_| ToolError::InvalidOption {
            key: "start_date".to_owned(),
            reason: format!("invalid start_date `{start_str}` (expected YYYY-MM-DD)"),
        })?
    };

    let mut dates: Vec<NaiveDate> = Vec::with_capacity(max_count);
    let mut cur = start;
    let mut guard = 0usize;

    while dates.len() < max_count && guard < 20_000 {
        cancel.check()?;
        guard += 1;
        match freq {
            "DAILY" => {
                if byday.is_empty() || byday.contains(&cur.weekday()) {
                    dates.push(cur);
                }
                cur = cur
                    .checked_add_days(Days::new(interval))
                    .ok_or_else(|| ToolError::Execution("date overflow".into()))?;
            }
            "WEEKLY" => {
                if byday.is_empty() {
                    dates.push(cur);
                    cur = cur
                        .checked_add_days(Days::new(interval * 7))
                        .ok_or_else(|| ToolError::Execution("date overflow".into()))?;
                } else {
                    let week_start = cur;
                    for offset in 0..7u64 {
                        if let Some(d) = week_start.checked_add_days(Days::new(offset)) {
                            if d >= start && byday.contains(&d.weekday()) && dates.len() < max_count
                            {
                                dates.push(d);
                            }
                        }
                    }
                    cur = week_start
                        .checked_add_days(Days::new(interval * 7))
                        .ok_or_else(|| ToolError::Execution("date overflow".into()))?;
                }
            }
            "MONTHLY" => {
                dates.push(cur);
                cur = add_months(cur, interval as u32);
            }
            "YEARLY" => {
                dates.push(cur);
                cur = add_months(cur, (interval as u32) * 12);
            }
            other => {
                return Err(ToolError::InvalidInput(format!(
                    "unsupported RRULE FREQ `{other}` (supported: DAILY, WEEKLY, MONTHLY, YEARLY)"
                )));
            }
        }
    }

    let summary = format!(
        "RRULE: {rule_body}\nStart: {start}\nNext {} occurrences:",
        dates.len()
    );
    let mut out_lines = vec![summary];
    let formatted: Vec<String> = dates
        .iter()
        .map(|d| format!("{} ({})", d.format("%Y-%m-%d"), d.format("%A")))
        .collect();
    for (i, item) in formatted.iter().enumerate() {
        out_lines.push(format!("  {:>2}. {item}", i + 1));
    }

    let structured = json!({
        "rrule": rule_body,
        "start_date": start.to_string(),
        "occurrences": dates.iter().map(ToString::to_string).collect::<Vec<_>>(),
    });
    Ok(ToolOutput::with_structured(
        out_lines.join("\n"),
        structured,
    ))
}

fn add_months(d: NaiveDate, months: u32) -> NaiveDate {
    let total_m = (d.year() as i64) * 12 + (d.month0() as i64) + (months as i64);
    let ny = (total_m / 12) as i32;
    let nm = (total_m % 12) as u32 + 1;
    let mut day = d.day();
    while day > 28 {
        if let Some(valid) = NaiveDate::from_ymd_opt(ny, nm, day) {
            return valid;
        }
        day -= 1;
    }
    NaiveDate::from_ymd_opt(ny, nm, day).unwrap_or(d)
}

fn generate_ics(raw: &str) -> ToolResult<ToolOutput> {
    let mut fields = BTreeMap::<String, String>::new();
    if raw.starts_with('{') {
        let val: Value = serde_json::from_str(raw)
            .map_err(|e| ToolError::InvalidInput(format!("invalid JSON event spec: {e}")))?;
        if let Some(obj) = val.as_object() {
            for (k, v) in obj {
                let s = v
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| v.to_string());
                fields.insert(k.to_ascii_lowercase(), s);
            }
        }
    } else {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let eq_pos = trimmed.find('=');
            let colon_pos = trimmed.find(':');
            let pair = match (eq_pos, colon_pos) {
                (Some(e), Some(c)) if e < c => trimmed.split_once('='),
                (Some(_), None) => trimmed.split_once('='),
                (_, Some(_)) => trimmed.split_once(':'),
                (None, None) => None,
            };
            if let Some((k, v)) = pair {
                fields.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
        }
    }

    let summary = fields
        .get("summary")
        .or_else(|| fields.get("title"))
        .cloned()
        .unwrap_or_else(|| "Team Sync".to_owned());
    let dtstart = fields
        .get("dtstart")
        .or_else(|| fields.get("start"))
        .cloned()
        .unwrap_or_else(|| "20260601T090000Z".to_owned());
    let dtend = fields
        .get("dtend")
        .or_else(|| fields.get("end"))
        .cloned()
        .unwrap_or_else(|| "20260601T100000Z".to_owned());
    let location = fields.get("location").cloned().unwrap_or_default();
    let description = fields.get("description").cloned().unwrap_or_default();
    let rrule = fields.get("rrule").cloned().unwrap_or_default();
    let dtstamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let uid = format!("{}@ferkit.local", uuid::Uuid::new_v4());

    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".to_owned(),
        "PRODID:-//FerKit//iCalendar Tool//EN".to_owned(),
        "CALSCALE:GREGORIAN".to_owned(),
        "BEGIN:VEVENT".to_owned(),
        format!("UID:{uid}"),
        format!("DTSTAMP:{dtstamp}"),
        format!("DTSTART:{dtstart}"),
        format!("DTEND:{dtend}"),
        format!("SUMMARY:{summary}"),
    ];
    if !location.is_empty() {
        lines.push(format!("LOCATION:{location}"));
    }
    if !description.is_empty() {
        lines.push(format!("DESCRIPTION:{}", description.replace('\n', "\\n")));
    }
    if !rrule.is_empty() {
        lines.push(format!("RRULE:{}", rrule.trim_start_matches("RRULE:")));
    }
    lines.push("END:VEVENT".to_owned());
    lines.push("END:VCALENDAR".to_owned());

    Ok(ToolOutput::text(lines.join("\r\n")))
}
