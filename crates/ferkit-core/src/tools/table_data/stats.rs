use super::rows::{number, read_table};
use super::table_tool::report;
use crate::tools::table::TableData;
use crate::{CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolResult};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn stats(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    analyze(&read_table(input, o, cancel)?, false, cancel)
}
pub(super) fn profile(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    analyze(&read_table(input, o, cancel)?, true, cancel)
}
fn ratio(a: usize, b: usize) -> Option<f64> {
    (b > 0).then_some(a as f64 / b as f64)
}
fn quantile(values: &[f64], p: f64) -> f64 {
    let position = p * (values.len() - 1) as f64;
    let t = position.fract();
    values[position.floor() as usize] * (1. - t) + values[position.ceil() as usize] * t
}
fn analyze(table: &TableData, profile: bool, cancel: &CancellationToken) -> ToolResult<ToolOutput> {
    let total = table.rows.len();
    let mut columns = Vec::new();
    for (i, name) in table.headers.iter().enumerate() {
        cancel.check()?;
        let mut counts = BTreeMap::new();
        let mut kinds = BTreeSet::new();
        let mut numeric = Vec::new();
        let mut missing = 0;
        let (mut mean, mut m2) = (0.0, 0.0);
        for row in &table.rows {
            cancel.check()?;
            let cell = row[i].as_str();
            if cell.is_empty() {
                missing += 1;
                continue;
            }
            *counts.entry(cell).or_insert(0usize) += 1;
            if let Some(x) = number(cell) {
                kinds.insert("number");
                numeric.push(x);
                crate::tools::util::update_moments(&mut mean, &mut m2, numeric.len(), x);
            } else if cell.parse::<bool>().is_ok() {
                kinds.insert("boolean");
            } else {
                kinds.insert("text");
            }
        }
        let present = total - missing;
        let mut summary = json!({"name":name,"null_count":missing,"null_rate":ratio(missing,total),"unique":counts.len(),
            "duplicate_rate":ratio(present-counts.len(),present),"type":match kinds.len(){0=>"empty",1=>kinds.first().copied().unwrap_or_default(),_=>"mixed"},"types":kinds,
            "min":counts.keys().next(),"max":counts.keys().next_back()});
        if !profile {
            summary["frequencies"] = json!(counts);
        }
        let n = numeric.len();
        if n > 0 {
            numeric.sort_by(f64::total_cmp);
            let variance = m2 / n as f64;
            summary["numeric_count"] = json!(n);
            summary["min"] = json!(numeric.first());
            summary["max"] = json!(numeric.last());
            summary["mean"] = json!(mean);
            summary["median"] = json!(quantile(&numeric, 0.5));
            summary["variance"] = json!(variance);
            summary["stddev"] = json!(variance.sqrt());
            let sample = (n > 1).then(|| m2 / (n - 1) as f64);
            summary["sample_variance"] = json!(sample);
            summary["sample_stddev"] = json!(sample.map(f64::sqrt));
            if profile {
                let (q1, q3) = (quantile(&numeric, 0.25), quantile(&numeric, 0.75));
                let margin = 1.5 * (q3 - q1);
                let mut outliers = vec![];
                for (r, row) in table.rows.iter().enumerate() {
                    cancel.check()?;
                    if let Some(x) = number(&row[i]).filter(|&x| x < q1 - margin || x > q3 + margin)
                    {
                        outliers.push(json!({"row":r+1,"value":x}));
                    }
                }
                summary["outliers"] = Value::Array(outliers);
            }
        }
        columns.push(summary);
    }
    let mut data = json!({"rows":total,"columns":columns});
    if profile {
        let unique = table.rows.iter().collect::<BTreeSet<_>>().len();
        data["duplicate_rate"] = json!(ratio(total - unique, total));
        data["duplicate_count"] = json!(total - unique);
    }
    report(data)
}
