use super::rows::{columns, index, list, number, project, Rows};
use super::table_tool::invalid;
use crate::{CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolResult};
use serde_json::{json, Value};
use std::cmp::Ordering;

enum Filter {
    All(Vec<Self>),
    Any(Vec<Self>),
    Test(usize, String, String),
}
impl Filter {
    fn parse(raw: &str, headers: &[String]) -> ToolResult<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(Self::All(vec![]));
        }
        if raw.starts_with(['[', '{']) {
            return Self::from_json(&serde_json::from_str(raw).map_err(invalid)?, headers);
        }
        for op in [">=", "<=", "!=", "==", "=", ">", "<"] {
            if let Some((name, value)) = raw.split_once(op) {
                return Ok(Self::Test(
                    index(headers, name.trim())?,
                    op.into(),
                    value.trim().to_owned(),
                ));
            }
        }
        Err(invalid("Expected column>=value or a JSON filter"))
    }
    fn from_json(v: &Value, h: &[String]) -> ToolResult<Self> {
        for kind in ["all", "any"] {
            if let Some(items) = v[kind].as_array() {
                let filters = items
                    .iter()
                    .map(|item| Self::from_json(item, h))
                    .collect::<ToolResult<_>>()?;
                return Ok(if kind == "all" {
                    Self::All(filters)
                } else {
                    Self::Any(filters)
                });
            }
        }
        let parts = v
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or_else(|| invalid("Expected [column, operator, value]"))?;
        let op = parts[1].as_str().unwrap_or_default();
        if !matches!(
            op,
            "=" | "==" | "!=" | "<" | "<=" | ">" | ">=" | "contains" | "starts_with" | "ends_with"
        ) {
            return Err(invalid(format!("Unknown operator {op}")));
        }
        let text = |x: &Value| {
            x.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| x.to_string())
        };
        Ok(Self::Test(
            index(h, &text(&parts[0]))?,
            op.to_owned(),
            text(&parts[2]),
        ))
    }
    fn matches(&self, row: &csv::StringRecord) -> bool {
        match self {
            Self::All(items) => items.iter().all(|f| f.matches(row)),
            Self::Any(items) => items.iter().any(|f| f.matches(row)),
            Self::Test(i, op, b) => {
                let a = &row[*i];
                let order = || match (number(a), number(b)) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    _ => a.cmp(b),
                };
                match op.as_str() {
                    "=" | "==" => a == b,
                    "!=" => a != b,
                    "<" => order().is_lt(),
                    "<=" => order().is_le(),
                    ">" => order().is_gt(),
                    ">=" => order().is_ge(),
                    "contains" => a.contains(b),
                    "starts_with" => a.starts_with(b),
                    _ => a.ends_with(b),
                }
            }
        }
    }
}

pub(super) fn query(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let mut source = Rows::new(input, o)?;
    let projection = columns(&source.headers, o.get_str("select", ""))?;
    let filter = Filter::parse(o.get_str("filter", ""), &source.headers)?;
    let mut order = Vec::new();
    for key in list(o.get_str("sort", ""))? {
        let name = key.strip_prefix('-').unwrap_or(&key);
        order.push((index(&source.headers, name)?, key.starts_with('-')));
    }
    let offset = o.get_i64("offset", 0) as usize;
    let limit = match o.get_i64("limit", 0) {
        0 => usize::MAX,
        n => n as usize,
    };
    let mut writer = csv::Writer::from_writer(Vec::new());
    let headers = project(&source.headers, &projection);
    writer.write_record(&headers).map_err(invalid)?;
    let mut sorted = Vec::new();
    let mut skipped = 0;
    let mut count = 0;
    let mut write = |row: &csv::StringRecord| {
        writer
            .write_record(projection.iter().map(|&i| &row[i]))
            .map_err(invalid)
    };
    for record in source.records() {
        cancel.check()?;
        let row = record.map_err(invalid)?;
        if !filter.matches(&row) {
            continue;
        }
        if !order.is_empty() {
            sorted.push(row);
            continue;
        }
        if skipped < offset {
            skipped += 1;
            continue;
        }
        write(&row)?;
        count += 1;
        if count == limit {
            break;
        }
    }
    if !order.is_empty() {
        sorted.sort_by(|a, b| {
            for &(i, desc) in &order {
                let cmp = match (number(&a[i]), number(&b[i])) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    (None, None) => a[i].cmp(&b[i]),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                };
                if !cmp.is_eq() {
                    return if desc { cmp.reverse() } else { cmp };
                }
            }
            Ordering::Equal
        });
        for row in sorted.iter().skip(offset).take(limit) {
            cancel.check()?;
            write(row)?;
            count += 1;
        }
    }
    let mut text = String::from_utf8(writer.into_inner().map_err(invalid)?).map_err(invalid)?;
    text.pop(); // csv::Writer terminates each record with a single LF.
    Ok(ToolOutput::with_structured(
        text,
        json!({"headers":headers,"rows":count,"format":"csv"}),
    ))
}
