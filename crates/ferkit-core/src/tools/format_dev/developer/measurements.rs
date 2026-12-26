use serde_json::{json, Value};

use super::developer_tool::{invalid, report};
use crate::{CancellationToken, ToolOptions, ToolOutput, ToolResult};

const TIME: &[(&str, f64)] = &[
    ("ns", 1e-9),
    ("µs", 1e-6),
    ("ms", 1e-3),
    ("s", 1.),
    ("min", 60.),
    ("h", 3600.),
    ("d", 86400.),
];
fn magnitude(raw: &str, units: &[(&str, f64)], default: f64) -> ToolResult<f64> {
    let raw = raw.trim();
    let bytes = raw.as_bytes();
    let is_sci_exp = |i: usize, ch: char| -> bool {
        if ch != 'e' && ch != 'E' {
            return false;
        }
        if !bytes[..i].iter().any(u8::is_ascii_digit) {
            return false;
        }
        let rest = &bytes[i + 1..];
        let rest = rest
            .strip_prefix(b"+")
            .or_else(|| rest.strip_prefix(b"-"))
            .unwrap_or(rest);
        rest.first().is_some_and(u8::is_ascii_digit)
    };
    let split = raw
        .char_indices()
        .find(|&(i, ch)| ch.is_alphabetic() && !is_sci_exp(i, ch))
        .map_or(raw.len(), |(i, _)| i);
    let n = raw[..split].trim().parse::<f64>().map_err(invalid)?;
    let unit = match raw[split..].trim() {
        "us" | "μs" => "µs",
        "k" => "K",
        s => s,
    };
    let factor = if unit.is_empty() {
        default
    } else {
        units
            .iter()
            .find(|(key, _)| *key == unit)
            .ok_or_else(|| invalid(format!("Unknown unit {unit}")))?
            .1
    };
    Ok(n * factor)
}

pub(super) fn human(raw: &str, o: &ToolOptions) -> ToolResult<ToolOutput> {
    let units: &[(&str, f64)] = match o.get_str("kind", "bytes") {
        "bytes" if o.get_str("system", "iec") == "iec" => &[
            ("B", 1.),
            ("KiB", 1024.),
            ("MiB", 1048576.),
            ("GiB", 1073741824.),
            ("TiB", 1099511627776.),
            ("PiB", 1125899906842624.),
        ],
        "bytes" => &[
            ("B", 1.),
            ("kB", 1e3),
            ("MB", 1e6),
            ("GB", 1e9),
            ("TB", 1e12),
            ("PB", 1e15),
        ],
        "duration" => TIME,
        "length" => &[("mm", 0.001), ("cm", 0.01), ("m", 1.), ("km", 1000.)],
        "mass" => &[("mg", 0.001), ("g", 1.), ("kg", 1000.), ("t", 1e6)],
        _ => &[
            ("", 1.),
            ("K", 1e3),
            ("M", 1e6),
            ("G", 1e9),
            ("T", 1e12),
            ("P", 1e15),
        ],
    };
    let value = if o.get_str("kind", "bytes") == "bytes" {
        super::super::math_bitwise::storage_bytes(raw)?
    } else {
        magnitude(raw, units, 1.)?
    };
    if !value.is_finite() {
        return Err(invalid("Expected a finite quantity"));
    }
    let precision = o.get_i64("precision", 2).clamp(0, 12) as usize;
    let text = if o.get_str("mode", "format") == "parse" {
        value.to_string()
    } else {
        let (unit, factor) = if value == 0.0 {
            units
                .iter()
                .find(|(_, factor)| *factor == 1.0)
                .unwrap_or(&units[0])
        } else {
            units
                .iter()
                .rev()
                .find(|(_, factor)| value.abs() >= *factor)
                .unwrap_or(&units[0])
        };
        let scaled = if value == 0.0 { 0.0 } else { value / factor };
        format!("{scaled:.precision$} {unit}").trim_end().to_owned()
    };
    Ok(ToolOutput::with_structured(
        text.clone(),
        json!({"value":value,"text":text}),
    ))
}

fn summarize(samples: &[Value], scale: f64, c: &CancellationToken) -> ToolResult<Value> {
    if samples.is_empty() {
        return Err(invalid("Sample groups must be nonempty"));
    }
    let (mut mean, mut m2) = (0., 0.);
    let mut times = Vec::with_capacity(samples.len());
    for sample in samples {
        c.check()?;
        let value = if let Some(n) = sample.as_f64() {
            n
        } else {
            magnitude(
                sample
                    .as_str()
                    .ok_or_else(|| invalid("Expected a duration"))?,
                TIME,
                scale,
            )? / scale
        };
        if !value.is_finite() || value < 0. {
            return Err(invalid("Expected finite, nonnegative timings"));
        }
        times.push(value);
        crate::tools::util::update_moments(&mut mean, &mut m2, times.len(), value);
    }
    times.sort_by(f64::total_cmp);
    let n = times.len();
    let median = times[(n - 1) / 2] * 0.5 + times[n / 2] * 0.5;
    let rank = |p: usize| times[(p * n).div_ceil(100) - 1];
    let (p95, p99) = (rank(95), rank(99));
    if !m2.is_finite() {
        return Err(invalid("Timing variance exceeds numeric range"));
    }
    Ok(
        json!({"count":n,"mean":mean,"median":median,"stddev":(m2/n as f64).sqrt(),"p95":p95,"p99":p99}),
    )
}
pub(super) fn benchmark(
    raw: &str,
    o: &ToolOptions,
    c: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let unit = o.get_str("unit", "ms");
    let scale = magnitude(&format!("1{unit}"), TIME, 1.)?;
    let parsed = if raw.trim_start().starts_with(['[', '{']) {
        serde_json::from_str(raw).map_err(invalid)?
    } else {
        Value::Array(
            raw.split(|ch: char| ch == ',' || ch.is_whitespace())
                .filter(|s| !s.is_empty())
                .map(|s| json!(s))
                .collect(),
        )
    };
    let mut groups = serde_json::Map::new();
    match parsed {
        Value::Array(samples) => {
            groups.insert("samples".into(), summarize(&samples, scale, c)?);
        }
        Value::Object(map) if !map.is_empty() => {
            for (name, values) in map {
                let samples = values
                    .as_array()
                    .ok_or_else(|| invalid("Each group must contain an array"))?;
                groups.insert(name, summarize(samples, scale, c)?);
            }
        }
        _ => return Err(invalid("Expected timings or named groups")),
    }
    let baseline = o.get_str("baseline", "");
    if !baseline.is_empty() {
        let base = groups
            .get(baseline)
            .and_then(|g| g["mean"].as_f64())
            .ok_or_else(|| invalid("Unknown baseline"))?;
        if base == 0. {
            return Err(invalid("Baseline mean must be positive"));
        }
        for group in groups.values_mut() {
            group["change_percent"] =
                json!((group["mean"].as_f64().unwrap_or_default() / base - 1.) * 100.);
        }
    }
    report(json!({"unit":unit,"groups":groups}))
}
