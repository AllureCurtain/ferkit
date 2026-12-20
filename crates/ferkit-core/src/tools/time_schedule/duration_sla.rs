//! Duration, ISO-8601 (`PT1H30M`), SLA Uptime Budget & Bandwidth ETA Calculator (`duration-sla`).

use serde_json::json;

use crate::cancel::CancellationToken;
use crate::error::{ToolError, ToolResult};
use crate::schema::{OptionSpec, ToolOptions};
use crate::tool::{Tool, ToolCategory, ToolInput, ToolOutput, ToolSample};

/// Converts human/ISO-8601 durations across units, computes SRE SLA downtime budgets
/// (`99.9%`, `99.95%`, `99.99%`), and estimates file transfer ETAs (`10GB @ 100Mbps`).
pub struct DurationSlaTool;

impl Tool for DurationSlaTool {
    fn id(&self) -> &'static str {
        "duration-sla"
    }

    fn name(&self) -> &'static str {
        "Duration, SLA & Bandwidth Calc"
    }

    fn summary(&self) -> &'static str {
        "Convert durations (ISO-8601/human/seconds), calculate SRE SLA error budgets, and estimate transfer ETAs"
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::TimeSchedule
    }

    fn aliases(&self) -> &'static [&'static str] {
        &["sla", "duration", "bandwidth-eta"]
    }

    fn keywords(&self) -> &'static [&'static str] {
        &[
            "duration",
            "iso8601",
            "sla",
            "slo",
            "uptime",
            "downtime",
            "sre",
            "bandwidth",
            "eta",
            "transfer",
        ]
    }

    fn options_schema(&self) -> Vec<OptionSpec> {
        vec![OptionSpec::select_opt(
            "mode",
            "Mode",
            "Auto-detect or choose duration conversion, SLA downtime budget, or bandwidth transfer ETA",
            vec!["auto", "duration", "sla-budget", "bandwidth-eta"],
            "auto",
        )]
    }

    fn syntax_languages(
        &self,
        _options: &ToolOptions,
    ) -> (Option<&'static str>, Option<&'static str>) {
        (None, Some("json"))
    }

    fn sample_input(&self) -> Option<ToolSample> {
        Some(ToolSample::single("99.95%"))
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
                if trimmed.contains('@') {
                    "bandwidth-eta"
                } else if trimmed.ends_with('%')
                    || trimmed
                        .parse::<f64>()
                        .map(|n| n > 90.0 && n < 100.0)
                        .unwrap_or(false)
                {
                    "sla-budget"
                } else {
                    "duration"
                }
            }
            m => m,
        };

        match resolved {
            "duration" => compute_duration(trimmed),
            "sla-budget" => compute_sla(trimmed),
            "bandwidth-eta" => compute_bandwidth(trimmed),
            other => Err(ToolError::InvalidOption {
                key: "mode".to_owned(),
                reason: format!("unsupported mode `{other}`"),
            }),
        }
    }
}

fn compute_duration(raw: &str) -> ToolResult<ToolOutput> {
    let total_secs = parse_duration_seconds(raw)?;
    let ms = total_secs * 1000.0;
    let mins = total_secs / 60.0;
    let hours = total_secs / 3600.0;
    let days = total_secs / 86_400.0;
    let weeks = days / 7.0;

    let whole = total_secs.round().max(0.0) as u64;
    let d = whole / 86_400;
    let h = (whole % 86_400) / 3600;
    let m = (whole % 3600) / 60;
    let s = whole % 60;

    let mut iso = String::from("P");
    if d > 0 {
        iso.push_str(&format!("{d}D"));
    }
    if h > 0 || m > 0 || s > 0 || d == 0 {
        iso.push('T');
        if h > 0 {
            iso.push_str(&format!("{h}H"));
        }
        if m > 0 {
            iso.push_str(&format!("{m}M"));
        }
        if s > 0 || (d == 0 && h == 0 && m == 0) {
            iso.push_str(&format!("{s}S"));
        }
    }

    let human = format_hms(whole);
    let payload = json!({
        "input": raw,
        "human": human,
        "iso8601": iso,
        "milliseconds": round3(ms),
        "seconds": round3(total_secs),
        "minutes": round3(mins),
        "hours": round3(hours),
        "days": round3(days),
        "weeks": round3(weeks),
    });
    let text =
        serde_json::to_string_pretty(&payload).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, payload))
}

fn parse_duration_seconds(raw: &str) -> ToolResult<f64> {
    let s = raw.trim();
    if let Ok(n) = s.parse::<f64>() {
        return Ok(n);
    }

    // ISO-8601 PnDTnHnMnS
    let up = s.to_ascii_uppercase();
    if let Some(rest) = up.strip_prefix('P') {
        let mut total = 0.0f64;
        let mut in_time = false;
        let mut num = String::new();
        for c in rest.chars() {
            if c == 'T' {
                in_time = true;
                continue;
            }
            if c.is_ascii_digit() || c == '.' {
                num.push(c);
            } else {
                let v: f64 = num.parse().map_err(|_| {
                    ToolError::InvalidInput(format!("invalid ISO-8601 duration `{raw}`"))
                })?;
                num.clear();
                let mult = match (in_time, c) {
                    (false, 'Y') => 365.0 * 86_400.0,
                    (false, 'M') => 30.0 * 86_400.0,
                    (false, 'W') => 7.0 * 86_400.0,
                    (false, 'D') => 86_400.0,
                    (true, 'H') => 3600.0,
                    (true, 'M') => 60.0,
                    (true, 'S') => 1.0,
                    _ => {
                        return Err(ToolError::InvalidInput(format!(
                            "unknown ISO-8601 unit `{c}` in `{raw}`"
                        )))
                    }
                };
                total += v * mult;
            }
        }
        return Ok(total);
    }

    // Human tokens like `2d 4h 30m 15s` or `500ms`
    let mut total = 0.0f64;
    let mut matched = false;
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && (chars[i].is_whitespace() || chars[i] == ',') {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let n_start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
            i += 1;
        }
        let num_str: String = chars[n_start..i].iter().collect();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let u_start = i;
        while i < chars.len() && chars[i].is_ascii_alphabetic() {
            i += 1;
        }
        let unit: String = chars[u_start..i]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        let val: f64 = num_str.parse().map_err(|_| {
            ToolError::InvalidInput(format!("invalid duration token near `{num_str}{unit}`"))
        })?;
        let mult = match unit.as_str() {
            "ns" => 1e-9,
            "us" | "µs" => 1e-6,
            "ms" | "msec" | "millisecond" | "milliseconds" => 1e-3,
            "" | "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
            "d" | "day" | "days" => 86_400.0,
            "w" | "wk" | "wks" | "week" | "weeks" => 7.0 * 86_400.0,
            "y" | "yr" | "yrs" | "year" | "years" => 365.0 * 86_400.0,
            _ => {
                return Err(ToolError::InvalidInput(format!(
                    "unknown duration unit `{unit}`"
                )))
            }
        };
        total += val * mult;
        matched = true;
    }

    if !matched {
        return Err(ToolError::InvalidInput(format!(
            "could not parse `{raw}` as a duration"
        )));
    }
    Ok(total)
}

fn compute_sla(raw: &str) -> ToolResult<ToolOutput> {
    let cleaned = raw.trim().trim_end_matches('%').trim();
    let pct: f64 = cleaned.parse().map_err(|_| {
        ToolError::InvalidInput(format!(
            "invalid SLA percentage `{raw}` (e.g. `99.95%` or `99.99`)"
        ))
    })?;
    if !(0.0..=100.0).contains(&pct) {
        return Err(ToolError::InvalidInput(
            "SLA percentage must be between 0 and 100".into(),
        ));
    }
    let error_ratio = (100.0 - pct) / 100.0;
    let windows = [
        ("Daily (24h)", 86_400.0),
        ("Weekly (7d)", 7.0 * 86_400.0),
        ("Monthly (30d)", 30.0 * 86_400.0),
        ("Quarterly (90d)", 90.0 * 86_400.0),
        ("Yearly (365.25d)", 365.25 * 86_400.0),
    ];

    let mut lines = vec![
        format!(
            "SLA Availability Target: {pct}%  (Error Budget: {:.6}%)",
            100.0 - pct
        ),
        "-".repeat(64),
        format!("{:<20} {:<24} {}", "Window", "Allowed Downtime", "Seconds"),
        "-".repeat(64),
    ];
    let mut budgets = serde_json::Map::new();
    for (label, secs) in windows {
        let down = secs * error_ratio;
        let fmt = format_precise_seconds(down);
        lines.push(format!("{:<20} {:<24} {:.2}s", label, fmt, down));
        budgets.insert(
            label.to_owned(),
            json!({"formatted": fmt, "seconds": round3(down)}),
        );
    }

    let structured = json!({
        "sla_percent": pct,
        "error_budget_percent": round6(100.0 - pct),
        "allowed_downtime": budgets,
    });
    Ok(ToolOutput::with_structured(lines.join("\n"), structured))
}

fn compute_bandwidth(raw: &str) -> ToolResult<ToolOutput> {
    let (size_part, rate_part) = raw.split_once('@').ok_or_else(|| {
        ToolError::InvalidInput(
            "expected `<size> @ <speed>` such as `10GB @ 100Mbps` or `2.5GiB @ 50MB/s`".into(),
        )
    })?;
    let bytes = parse_size_bytes(size_part.trim())?;
    let bytes_per_sec = parse_rate_bytes_per_sec(rate_part.trim())?;
    if bytes_per_sec <= 0.0 {
        return Err(ToolError::InvalidInput("transfer rate must be > 0".into()));
    }
    let seconds = bytes / bytes_per_sec;
    let eta = format_precise_seconds(seconds);
    let payload = json!({
        "size_bytes": bytes.round() as u64,
        "throughput_bytes_per_sec": round3(bytes_per_sec),
        "throughput_mbps": round3(bytes_per_sec * 8.0 / 1_000_000.0),
        "eta_seconds": round3(seconds),
        "eta_formatted": eta,
        "at_85_percent_efficiency": format_precise_seconds(seconds / 0.85),
    });
    let text =
        serde_json::to_string_pretty(&payload).map_err(|e| ToolError::Execution(e.to_string()))?;
    Ok(ToolOutput::with_structured(text, payload))
}

fn parse_size_bytes(s: &str) -> ToolResult<f64> {
    let idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '.' && !c.is_whitespace())
        .unwrap_or(s.len());
    let num: f64 = s[..idx]
        .trim()
        .parse()
        .map_err(|_| ToolError::InvalidInput(format!("invalid data size `{s}`")))?;
    let unit = s[idx..].trim().to_ascii_lowercase();
    let mult = match unit.as_str() {
        "" | "b" | "bytes" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        "kib" => 1024.0,
        "mib" => 1024.0f64.powi(2),
        "gib" => 1024.0f64.powi(3),
        "tib" => 1024.0f64.powi(4),
        _ => {
            return Err(ToolError::InvalidInput(format!(
                "unknown size unit `{unit}`"
            )))
        }
    };
    Ok(num * mult)
}

fn parse_rate_bytes_per_sec(s: &str) -> ToolResult<f64> {
    let idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '.' && !c.is_whitespace())
        .unwrap_or(s.len());
    let num: f64 = s[..idx]
        .trim()
        .parse()
        .map_err(|_| ToolError::InvalidInput(format!("invalid bandwidth rate `{s}`")))?;
    let unit = s[idx..].trim();
    let mult = match unit {
        "bps" | "b/s" => 1.0 / 8.0,
        "Kbps" | "kbps" | "kb/s" => 1e3 / 8.0,
        "Mbps" | "mbps" | "mb/s" => 1e6 / 8.0,
        "Gbps" | "gbps" | "gb/s" => 1e9 / 8.0,
        "B/s" => 1.0,
        "KB/s" => 1e3,
        "MB/s" => 1e6,
        "GB/s" => 1e9,
        "KiB/s" => 1024.0,
        "MiB/s" => 1024.0f64.powi(2),
        "GiB/s" => 1024.0f64.powi(3),
        _ => {
            return Err(ToolError::InvalidInput(format!(
                "unknown speed unit `{unit}` (try Mbps, Gbps, MB/s)"
            )))
        }
    };
    Ok(num * mult)
}

fn format_hms(whole: u64) -> String {
    let d = whole / 86_400;
    let h = (whole % 86_400) / 3600;
    let m = (whole % 3600) / 60;
    let s = whole % 60;
    let mut parts = Vec::new();
    if d > 0 {
        parts.push(format!("{d}d"));
    }
    if h > 0 {
        parts.push(format!("{h}h"));
    }
    if m > 0 {
        parts.push(format!("{m}m"));
    }
    if s > 0 || parts.is_empty() {
        parts.push(format!("{s}s"));
    }
    parts.join(" ")
}

fn format_precise_seconds(secs: f64) -> String {
    if secs < 1.0 {
        return format!("{:.1}ms", secs * 1000.0);
    }
    if secs < 60.0 {
        return format!("{secs:.2}s");
    }
    format_hms(secs.round() as u64)
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}
