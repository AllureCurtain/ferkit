use super::rows::{self, columns, index, number, project, read_pair, read_table, Row};
use super::table_tool::{csv_output, invalid, report};
use crate::tools::table::TableData;
use crate::{CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolResult};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) fn dedup(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let table = read_table(input, o, cancel)?;
    let keys = columns(&table.headers, o.get_str("keys", "[1]"))?;
    let mut groups = HashMap::new();
    for (i, row) in table.rows.iter().enumerate() {
        cancel.check()?;
        let group = groups.entry(project(row, &keys)).or_insert((i, i));
        group.1 = i;
    }
    let mut rows = Vec::new();
    for (i, row) in table.rows.into_iter().enumerate() {
        cancel.check()?;
        let (first, last) = groups[&project(&row, &keys)];
        if match o.get_str("keep", "first") {
            "last" => i == last,
            "duplicates" => first != last,
            _ => i == first,
        } {
            rows.push(row);
        }
    }
    csv_output(&TableData {
        headers: table.headers,
        rows,
    })
}

pub(super) fn join(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let (left, right) = read_pair(input, o, cancel)?;
    let keys = o.get_str("keys", "[1]");
    let lhs = columns(&left.headers, keys)?;
    let rhs = columns(
        &right.headers,
        match o.get_str("right_keys", "") {
            "" => keys,
            s => s,
        },
    )?;
    if lhs.len() != rhs.len() {
        return Err(invalid("Join key counts do not match"));
    }
    let extra: Vec<_> = (0..right.headers.len())
        .filter(|i| !rhs.contains(i))
        .collect();
    let width = left.headers.len();
    let mut headers = left.headers;
    for &i in &extra {
        let mut name = right.headers[i].clone();
        while headers.contains(&name) {
            name.push_str("_right");
        }
        headers.push(name);
    }
    let mut lookup = HashMap::new();
    for (i, row) in right.rows.iter().enumerate() {
        cancel.check()?;
        lookup
            .entry(project(row, &rhs))
            .or_insert_with(Vec::new)
            .push(i);
    }
    let mut matched = vec![false; right.rows.len()];
    let mode = o.get_str("join", "inner");
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(&headers).map_err(invalid)?;
    let mut count = 0;
    let blank = vec![String::new(); right.headers.len()];
    let mut emit = |a: &Row, b: &Row| -> ToolResult<()> {
        cancel.check()?;
        if writer.get_ref().len() > 128 * 1024 * 1024 {
            return Err(invalid("Join output exceeds 128 MiB"));
        }
        writer
            .write_record(a.iter().chain(extra.iter().map(|&i| &b[i])))
            .map_err(invalid)?;
        count += 1;
        Ok(())
    };
    for row in &left.rows {
        cancel.check()?;
        if let Some(indices) = lookup.get(&project(row, &lhs)) {
            for &i in indices {
                matched[i] = true;
                emit(row, &right.rows[i])?;
            }
        } else if mode != "inner" {
            emit(row, &blank)?;
        }
    }
    if mode == "full" {
        for (i, row) in right.rows.iter().enumerate() {
            if !matched[i] {
                let mut left = vec![String::new(); width];
                for (&l, &r) in lhs.iter().zip(&rhs) {
                    left[l].clone_from(&row[r]);
                }
                emit(&left, row)?;
            }
        }
    }
    let mut text = String::from_utf8(writer.into_inner().map_err(invalid)?).map_err(invalid)?;
    text.pop();
    Ok(ToolOutput::with_structured(
        text,
        json!({"headers":headers,"rows":count,"format":"csv"}),
    ))
}

fn keyed(
    table: &TableData,
    keys: &[usize],
    cancel: &CancellationToken,
) -> ToolResult<BTreeMap<Row, usize>> {
    let mut lookup = BTreeMap::new();
    for (i, row) in table.rows.iter().enumerate() {
        cancel.check()?;
        if let Some(old) = lookup.insert(project(row, keys), i) {
            return Err(invalid(format!(
                "Duplicate key in records {} and {}",
                old + 1,
                i + 1
            )));
        }
    }
    Ok(lookup)
}
pub(super) fn diff(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let (left, right) = read_pair(input, o, cancel)?;
    let lhs = columns(&left.headers, o.get_str("keys", "[1]"))?;
    let rhs = lhs
        .iter()
        .map(|&i| index(&right.headers, &left.headers[i]))
        .collect::<ToolResult<Vec<_>>>()?;
    let a = keyed(&left, &lhs, cancel)?;
    let b = keyed(&right, &rhs, cancel)?;
    let mut fields = left
        .headers
        .iter()
        .chain(&right.headers)
        .collect::<BTreeSet<_>>();
    for name in rows::list(o.get_str("ignore_columns", ""))? {
        fields.remove(&name);
    }
    let mut pairs = Vec::new();
    for name in fields {
        let find = |h: &[String]| {
            if h.contains(name) {
                index(h, name).map(Some)
            } else {
                Ok(None)
            }
        };
        pairs.push((name, find(&left.headers)?, find(&right.headers)?));
    }
    let mut changes = vec![];
    for key in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        cancel.check()?;
        match (a.get(key), b.get(key)) {
            (Some(&i), Some(&j)) => {
                for (name, x, y) in &pairs {
                    let before = x.map(|k| &left.rows[i][k]);
                    let after = y.map(|k| &right.rows[j][k]);
                    if before != after {
                        changes.push(json!({"kind":"modified","key":key,"column":name,"left_row":i+1,"right_row":j+1,"before":before,"after":after}));
                    }
                }
            }
            (Some(&i), None) => changes
                .push(json!({"kind":"removed","key":key,"left_row":i+1,"before":left.rows[i]})),
            (None, Some(&j)) => changes
                .push(json!({"kind":"added","key":key,"right_row":j+1,"after":right.rows[j]})),
            _ => {}
        }
    }
    report(json!({"total_changes":changes.len(),"changes":changes}))
}

pub(super) fn pivot(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let table = read_table(input, o, cancel)?;
    let keys = columns(&table.headers, o.get_str("rows", "[1]"))?;
    let mut headers = project(&table.headers, &keys);
    let mut rows = Vec::new();
    if o.get_str("direction", "pivot") == "unpivot" {
        let value_cols = table.headers.len().saturating_sub(keys.len());
        let output_cols = keys.len().saturating_add(2);
        let output_cells = table
            .rows
            .len()
            .saturating_mul(value_cols)
            .saturating_mul(output_cols);
        if output_cells > 4_000_000 {
            return Err(invalid("Unpivot exceeds 4 million cells"));
        }
        headers.extend(["column".to_owned(), "value".to_owned()]);
        for row in &table.rows {
            cancel.check()?;
            for (i, name) in table
                .headers
                .iter()
                .enumerate()
                .filter(|(i, _)| !keys.contains(i))
            {
                let mut result = project(row, &keys);
                result.extend([name.clone(), row[i].clone()]);
                rows.push(result);
            }
        }
        return csv_output(&TableData { headers, rows });
    }
    let column = index(&table.headers, o.get_str("column", "2"))?;
    let value = index(&table.headers, o.get_str("value", "3"))?;
    let mut groups: BTreeMap<Row, BTreeMap<&str, (usize, f64)>> = BTreeMap::new();
    let mut names = BTreeSet::new();
    let op = o.get_str("aggregate", "sum");
    for (i, row) in table.rows.iter().enumerate() {
        cancel.check()?;
        let name = &row[column];
        names.insert(name);
        let (n, total) = groups
            .entry(project(row, &keys))
            .or_default()
            .entry(name)
            .or_default();
        let v = if op == "count" {
            1.
        } else {
            number(&row[value])
                .ok_or_else(|| invalid(format!("Non-numeric value at record {}", i + 1)))?
        };
        *total = match op {
            "min" if *n > 0 => v.min(*total),
            "max" if *n > 0 => v.max(*total),
            _ => *total + v,
        };
        *n += 1;
    }
    if names.len().saturating_mul(groups.len()) > 4000000 {
        return Err(invalid("Pivot exceeds 4 million cells"));
    }
    headers.extend(names.iter().copied().cloned());
    for (mut key, group) in groups {
        cancel.check()?;
        for name in &names {
            key.push(
                group
                    .get(name.as_str())
                    .map(|&(n, sum)| if op == "mean" { sum / n as f64 } else { sum })
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            );
        }
        rows.push(key);
    }
    csv_output(&TableData { headers, rows })
}
