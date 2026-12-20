//! iCalendar (`.ics`) Parser, RFC 5545 `RRULE` Expander & `.ics` Generator (`ical-tool`).

use std::collections::BTreeMap;
use std::str::FromStr;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use icalendar::{Calendar, Component as _, Event, EventLike as _, Property};
use rrule::RRuleSet;
use serde_json::{json, Map, Value};

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Confidence, Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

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
                "Optional start date for RRULE expansion (defaults to input DTSTART, else today UTC)",
                "",
            ),
        ]
    }

    fn syntax_languages(
        &self,
        options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        match options.get_str("mode", "auto") {
            "generate-ics" => (None, None),
            _ => (None, Some("json")),
        }
    }

    fn output_extension(&self, options: &ToolOptions) -> &'static str {
        match options.get_str("mode", "auto") {
            "generate-ics" => "ics",
            _ => "json",
        }
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single(
            "RRULE:FREQ=WEEKLY;INTERVAL=1;BYDAY=MO,WE,FR;COUNT=6",
        ))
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
            "parse-ics" => parse_ics(trimmed, cancel),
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

fn parse_ics(raw: &str, cancel: &CancellationToken) -> ToolResult<ToolOutput> {
    let calendar = Calendar::from_str(raw)
        .map_err(|e| ToolError::InvalidInput(format!("invalid iCalendar input: {e}")))?;

    let mut events = Vec::new();
    for event in calendar.events() {
        cancel.check()?;
        let mut ev = Map::new();
        let mut attendees: Vec<String> = Vec::new();

        for property in event.properties().values() {
            collect_event_property(property, &mut ev, &mut attendees);
        }
        for property in event.multi_properties().values().flatten() {
            collect_event_property(property, &mut ev, &mut attendees);
        }
        if !attendees.is_empty() {
            ev.insert("attendees".into(), json!(attendees));
        }
        events.push(Value::Object(ev));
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

fn collect_event_property(
    property: &Property,
    ev: &mut Map<String, Value>,
    attendees: &mut Vec<String>,
) {
    let key = property.key().to_ascii_lowercase();
    if key == "attendee" {
        attendees.push(property.value().to_owned());
    } else {
        ev.insert(key, Value::String(property.value().to_owned()));
    }
}

fn strip_rrule_prefix(line: &str) -> &str {
    let trimmed = line.trim();
    if trimmed.len() >= 6
        && trimmed.is_char_boundary(6)
        && trimmed[..6].eq_ignore_ascii_case("RRULE:")
    {
        trimmed[6..].trim()
    } else {
        trimmed
    }
}

fn extract_dtstart(raw: &str) -> Option<NaiveDate> {
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((lhs, rhs)) = trimmed.split_once(':') else {
            continue;
        };
        let property_name = lhs.split(';').next().unwrap_or(lhs);
        if !property_name.eq_ignore_ascii_case("DTSTART") {
            continue;
        }
        let value = rhs.trim();
        if value.len() >= 8 && value.as_bytes()[..8].iter().all(u8::is_ascii_digit) {
            if let Ok(date) = NaiveDate::parse_from_str(&value[..8], "%Y%m%d") {
                return Some(date);
            }
        }
        let date_part = value
            .split('T')
            .next()
            .unwrap_or(value)
            .split(' ')
            .next()
            .unwrap_or(value);
        if let Ok(date) = NaiveDate::parse_from_str(date_part, "%Y-%m-%d") {
            return Some(date);
        }
    }
    None
}

fn expand_rrule(
    raw: &str,
    start_str: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    cancel.check()?;
    let rule_line = raw
        .lines()
        .find(|l| l.to_ascii_uppercase().contains("FREQ="))
        .unwrap_or(raw)
        .trim();
    let rule_body = strip_rrule_prefix(rule_line);
    if !rule_body.to_ascii_uppercase().contains("FREQ=") {
        return Err(ToolError::InvalidInput(
            "missing required FREQ= in RRULE".into(),
        ));
    }

    let start = if start_str.is_empty() {
        extract_dtstart(raw).unwrap_or_else(|| Utc::now().date_naive())
    } else {
        NaiveDate::parse_from_str(start_str, "%Y-%m-%d").map_err(|_| ToolError::InvalidOption {
            key: "start_date".to_owned(),
            reason: format!("invalid start_date `{start_str}` (expected YYYY-MM-DD)"),
        })?
    };

    let normalized_rule = rule_body.to_ascii_uppercase();
    let rrule_source = format!(
        "DTSTART:{}T000000Z\nRRULE:{normalized_rule}",
        start.format("%Y%m%d")
    );
    let rule_set = RRuleSet::from_str(&rrule_source)
        .map_err(|e| ToolError::InvalidInput(format!("invalid RRULE: {e}")))?;
    let limit_u16 = limit.clamp(1, 100) as u16;
    let result = rule_set.all(limit_u16);

    let occurrences: Vec<NaiveDate> = result.dates.into_iter().map(|dt| dt.date_naive()).collect();

    let summary = format!(
        "RRULE: {rule_body}\nStart: {start}\nNext {} occurrences:",
        occurrences.len()
    );
    let mut out_lines = vec![summary];
    for (i, date) in occurrences.iter().enumerate() {
        cancel.check()?;
        let formatted = format!("{} ({})", date.format("%Y-%m-%d"), date.format("%A"));
        out_lines.push(format!("  {:>2}. {formatted}", i + 1));
    }

    let structured = json!({
        "rrule": rule_body,
        "start_date": start.to_string(),
        "occurrences": occurrences.iter().map(ToString::to_string).collect::<Vec<_>>(),
    });
    Ok(ToolOutput::with_structured(
        out_lines.join("\n"),
        structured,
    ))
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
    let dtstart = normalize_datetime(
        fields
            .get("dtstart")
            .or_else(|| fields.get("start"))
            .map(String::as_str)
            .unwrap_or("20260601T090000Z"),
    );
    let dtend = normalize_datetime(
        fields
            .get("dtend")
            .or_else(|| fields.get("end"))
            .map(String::as_str)
            .unwrap_or("20260601T100000Z"),
    );
    let location = fields.get("location").cloned().unwrap_or_default();
    let description = fields.get("description").cloned().unwrap_or_default();
    let rrule = fields.get("rrule").cloned().unwrap_or_default();

    let uid = format!("{}@ferkit.local", uuid::Uuid::new_v4());
    let mut calendar = Calendar::empty();
    calendar.append_property(Property::new("VERSION", "2.0"));
    calendar.append_property(Property::new("PRODID", "-//FerKit//iCalendar Tool//EN"));
    calendar.append_property(Property::new("CALSCALE", "GREGORIAN"));

    let mut event = Event::new();
    event.uid(&uid);
    event.timestamp(Utc::now());
    event.add_property("DTSTART", dtstart);
    event.add_property("DTEND", dtend);
    event.summary(&summary);
    if !location.is_empty() {
        event.location(&location);
    }
    if !description.is_empty() {
        event.description(&description);
    }
    if !rrule.is_empty() {
        let rule_body = strip_rrule_prefix(&rrule);
        if !rule_body.is_empty() {
            event.add_property("RRULE", rule_body);
        }
    }
    calendar.push(event.done());

    Ok(ToolOutput::text(calendar.to_string()))
}

fn normalize_datetime(raw: &str) -> String {
    let value = raw.trim();
    if is_basic_ical_datetime(value) {
        return value.to_owned();
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(value) {
        return dt.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ").to_string();
    }
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(value, fmt) {
            return dt.format("%Y%m%dT%H%M%S").to_string();
        }
    }
    for fmt in ["%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(value, fmt) {
            return dt.format("%Y%m%dT%H%M%S").to_string();
        }
    }
    if let Ok(date) = NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        return date.format("%Y%m%d").to_string();
    }
    value.to_owned()
}

fn is_basic_ical_datetime(value: &str) -> bool {
    let bytes = value.as_bytes();
    match bytes.len() {
        8 => bytes.iter().all(u8::is_ascii_digit),
        15 => {
            bytes[..8].iter().all(u8::is_ascii_digit)
                && bytes[8] == b'T'
                && bytes[9..].iter().all(u8::is_ascii_digit)
        }
        16 => {
            bytes[..8].iter().all(u8::is_ascii_digit)
                && bytes[8] == b'T'
                && bytes[9..15].iter().all(u8::is_ascii_digit)
                && matches!(bytes[15], b'Z' | b'z')
        }
        _ => false,
    }
}
