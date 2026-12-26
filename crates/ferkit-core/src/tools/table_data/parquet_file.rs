use super::rows::{self, columns};
use super::table_tool::{file_data, invalid, report};
use crate::{CancellationToken, ToolInput, ToolOptions, ToolOutput, ToolResult, ToolSample};
use parquet::basic::{ConvertedType, LogicalType, Repetition, TimeUnit, Type as PhysicalType};
use parquet::data_type::{ByteArray, ByteArrayType, Decimal, Int32Type};
use parquet::file::properties::WriterProperties;
use parquet::file::reader::{ChunkReader, FileReader, SerializedFileReader};
use parquet::file::writer::SerializedFileWriter;
use parquet::record::Field;
use parquet::schema::types::{Type, TypePtr};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn sample() -> Option<ToolSample> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    let id_col = Type::primitive_type_builder("id", PhysicalType::INT32)
        .with_repetition(Repetition::REQUIRED)
        .build()
        .ok()?;
    let name_col = Type::primitive_type_builder("name", PhysicalType::BYTE_ARRAY)
        .with_repetition(Repetition::REQUIRED)
        .with_logical_type(Some(LogicalType::String))
        .build()
        .ok()?;
    let schema = Arc::new(
        Type::group_type_builder("schema")
            .with_fields(vec![Arc::new(id_col), Arc::new(name_col)])
            .build()
            .ok()?,
    );
    let props = Arc::new(WriterProperties::builder().build());
    let mut writer = SerializedFileWriter::new(Vec::new(), schema, props).ok()?;
    let mut rg = writer.next_row_group().ok()?;
    if let Some(mut col) = rg.next_column().ok()? {
        col.typed::<Int32Type>()
            .write_batch(&[1, 2], None, None)
            .ok()?;
        col.close().ok()?;
    }
    if let Some(mut col) = rg.next_column().ok()? {
        col.typed::<ByteArrayType>()
            .write_batch(
                &[ByteArray::from("Ada"), ByteArray::from("Bob")],
                None,
                None,
            )
            .ok()?;
        col.close().ok()?;
    }
    rg.close().ok()?;
    let data = STANDARD.encode(writer.into_inner().ok()?);
    Some(ToolSample::single(format!(
        "data:application/vnd.apache.parquet;base64,{data}"
    )))
}

pub(super) fn view(
    input: &ToolInput,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    if let ToolInput::File(path) = input {
        if o.get_str("input_encoding", "") != "data-uri" {
            return read(std::fs::File::open(path).map_err(invalid)?, o, cancel);
        }
    }
    read(bytes::Bytes::from(file_data(input, o)?), o, cancel)
}

fn read<R: ChunkReader + 'static>(
    input: R,
    o: &ToolOptions,
    cancel: &CancellationToken,
) -> ToolResult<ToolOutput> {
    let reader = SerializedFileReader::new(input).map_err(invalid)?;
    let meta = reader.metadata();
    let root_schema = meta.file_metadata().schema();
    let top_fields = root_schema.get_fields();
    let names = top_fields
        .iter()
        .map(|f| f.name().to_string())
        .collect::<Vec<_>>();
    let selected = columns(&names, o.get_str("select", ""))?;
    let headers = rows::project(&names, &selected);
    let fields = top_fields
        .iter()
        .map(|f| {
            json!({
                "name": f.name(),
                "type": format_schema_type(f),
                "nullable": f.get_basic_info().repetition() != Repetition::REQUIRED,
            })
        })
        .collect::<Vec<_>>();
    let groups = meta
        .row_groups()
        .iter()
        .enumerate()
        .map(|(i, g)| {
            json!({
                "index": i + 1,
                "rows": g.num_rows(),
                "bytes": g.total_byte_size(),
            })
        })
        .collect::<Vec<_>>();
    let format = o.get_str("output", "jsonl");
    let mut info = json!({
        "schema": fields,
        "row_groups": groups,
        "total_rows": meta.file_metadata().num_rows(),
        "headers": headers,
        "format": format,
    });
    if format == "schema" {
        return report(info);
    }

    let mut group_indices = Vec::new();
    for n in rows::list(o.get_str("row_groups", ""))? {
        let group = n.parse::<usize>().map_err(invalid)?;
        if group == 0 || group > groups.len() {
            return Err(invalid(format!("Unknown row group {group}")));
        }
        group_indices.push(group - 1);
    }
    if group_indices.is_empty() {
        group_indices = (0..meta.num_row_groups()).collect();
    }

    let projected_fields: Vec<TypePtr> = selected
        .iter()
        .map(|&idx| {
            top_fields
                .get(idx)
                .cloned()
                .ok_or_else(|| invalid(format!("Column index {idx} out of bounds")))
        })
        .collect::<ToolResult<Vec<_>>>()?;
    let projected_schema = Type::group_type_builder(root_schema.name())
        .with_fields(projected_fields.clone())
        .build()
        .map_err(invalid)?;

    let offset = o.get_i64("offset", 0).max(0) as usize;
    let limit_raw = o.get_i64("limit", 100);
    let limit = if limit_raw > 0 {
        Some(limit_raw as usize)
    } else {
        None
    };

    let mut writer = csv::Writer::from_writer(Vec::new());
    let mut text = String::new();
    let mut skipped = 0usize;
    let mut count = 0usize;
    if format == "csv" {
        writer.write_record(&headers).map_err(invalid)?;
    }

    'groups: for group_idx in group_indices {
        cancel.check()?;
        let rg = reader.get_row_group(group_idx).map_err(invalid)?;
        let iter = rg
            .get_row_iter(Some(projected_schema.clone()))
            .map_err(invalid)?;
        for row_res in iter {
            cancel.check()?;
            let row = row_res.map_err(invalid)?;
            if skipped < offset {
                skipped += 1;
                continue;
            }
            if let Some(max_rows) = limit {
                if count >= max_rows {
                    break 'groups;
                }
            }

            let mut obj = serde_json::Map::new();
            for (name, field_type) in headers.iter().zip(&projected_fields) {
                let field = row
                    .get_column_iter()
                    .find(|(col_name, _)| col_name.as_str() == name.as_str())
                    .map(|(_, f)| f)
                    .ok_or_else(|| invalid(format!("Missing column {name}")))?;
                let (cell, value) = format_field(field, field_type);
                if format == "csv" {
                    writer.write_field(&cell).map_err(invalid)?;
                } else {
                    obj.insert(name.clone(), value);
                }
            }

            if format == "csv" {
                writer.write_record(None::<&[u8]>).map_err(invalid)?;
            } else {
                if count > 0 {
                    text.push('\n');
                }
                text.push_str(&Value::Object(obj).to_string());
            }
            count += 1;
        }
    }

    if format == "csv" {
        text = String::from_utf8(writer.into_inner().map_err(invalid)?).map_err(invalid)?;
        text.pop();
    }
    info["rows"] = json!(count);
    Ok(ToolOutput::with_structured(text, info))
}

fn format_schema_type(col: &Type) -> String {
    let info = col.get_basic_info();
    if let Some(lt) = info.logical_type_ref() {
        return match lt {
            LogicalType::String => "Utf8".to_string(),
            LogicalType::Date => "Date".to_string(),
            LogicalType::Decimal(d) => format!("Decimal({}, {})", d.precision, d.scale),
            LogicalType::Timestamp(ts) => {
                let unit = match ts.unit {
                    TimeUnit::MILLIS => "MILLIS",
                    TimeUnit::MICROS => "MICROS",
                    TimeUnit::NANOS => "NANOS",
                };
                if ts.is_adjusted_to_u_t_c {
                    format!("Timestamp({unit}, UTC)")
                } else {
                    format!("Timestamp({unit})")
                }
            }
            other => format!("{other:?}"),
        };
    }
    match info.converted_type() {
        ConvertedType::UTF8 => return "Utf8".to_string(),
        ConvertedType::DATE => return "Date".to_string(),
        ConvertedType::DECIMAL => {
            if let Type::PrimitiveType {
                precision, scale, ..
            } = col
            {
                return format!("Decimal({precision}, {scale})");
            }
        }
        ConvertedType::TIMESTAMP_MILLIS => return "Timestamp(MILLIS, UTC)".to_string(),
        ConvertedType::TIMESTAMP_MICROS => return "Timestamp(MICROS, UTC)".to_string(),
        ConvertedType::NONE => {}
        other => return format!("{other:?}"),
    }
    match col {
        Type::PrimitiveType { physical_type, .. } => format!("{physical_type:?}"),
        Type::GroupType { .. } => "Group".to_string(),
    }
}

fn column_decimal_scale(col: &Type) -> Option<i32> {
    let info = col.get_basic_info();
    if let Some(LogicalType::Decimal(d)) = info.logical_type_ref() {
        return Some(d.scale);
    }
    if info.converted_type() == ConvertedType::DECIMAL {
        if let Type::PrimitiveType { scale, .. } = col {
            return Some(*scale);
        }
    }
    None
}

fn timestamp_unit_params(unit: &TimeUnit) -> (i128, usize) {
    match unit {
        TimeUnit::MILLIS => (1_000, 3),
        TimeUnit::MICROS => (1_000_000, 6),
        TimeUnit::NANOS => (1_000_000_000, 9),
    }
}

fn column_timestamp_type(col: &Type) -> Option<(i128, usize, bool)> {
    let info = col.get_basic_info();
    if let Some(LogicalType::Timestamp(ts)) = info.logical_type_ref() {
        let (scale, frac_width) = timestamp_unit_params(&ts.unit);
        return Some((scale, frac_width, ts.is_adjusted_to_u_t_c));
    }
    match info.converted_type() {
        ConvertedType::TIMESTAMP_MILLIS => Some((1_000, 3, true)),
        ConvertedType::TIMESTAMP_MICROS => Some((1_000_000, 6, true)),
        _ => None,
    }
}

fn is_date_column(col: &Type) -> bool {
    let info = col.get_basic_info();
    matches!(info.logical_type_ref(), Some(LogicalType::Date))
        || info.converted_type() == ConvertedType::DATE
}

fn is_string_column(col: &Type) -> bool {
    let info = col.get_basic_info();
    matches!(info.logical_type_ref(), Some(LogicalType::String))
        || info.converted_type() == ConvertedType::UTF8
}

fn format_field(field: &Field, col: &Type) -> (String, Value) {
    match field {
        Field::Null => (String::new(), Value::Null),
        Field::Bool(b) => (b.to_string(), Value::Bool(*b)),
        Field::Byte(v) => (v.to_string(), Value::from(*v)),
        Field::Short(v) => (v.to_string(), Value::from(*v)),
        Field::Int(v) => {
            if is_date_column(col) {
                let s = format_date(*v);
                (s.clone(), Value::String(s))
            } else if let Some(scale) = column_decimal_scale(col) {
                let s = format_decimal_i128(i128::from(*v), scale);
                (s.clone(), Value::String(s))
            } else {
                (v.to_string(), Value::from(*v))
            }
        }
        Field::Long(v) => {
            if let Some((scale, frac_width, is_utc)) = column_timestamp_type(col) {
                let s = format_timestamp(*v, scale, frac_width, is_utc);
                (s.clone(), Value::String(s))
            } else if let Some(scale) = column_decimal_scale(col) {
                let s = format_decimal_i128(i128::from(*v), scale);
                (s.clone(), Value::String(s))
            } else {
                (v.to_string(), Value::from(*v))
            }
        }
        Field::UByte(v) => (v.to_string(), Value::from(*v)),
        Field::UShort(v) => (v.to_string(), Value::from(*v)),
        Field::UInt(v) => (v.to_string(), Value::from(*v)),
        Field::ULong(v) => (v.to_string(), Value::from(*v)),
        Field::Float16(v) => float_cell(f64::from(*v)),
        Field::Float(v) => float_cell(f64::from(*v)),
        Field::Double(v) => float_cell(*v),
        Field::Decimal(dec) => {
            let s = format_decimal_field(dec);
            (s.clone(), Value::String(s))
        }
        Field::Str(s) => (s.clone(), Value::String(s.clone())),
        Field::Bytes(b) => {
            let s = if let Some(scale) = column_decimal_scale(col) {
                match decode_be_signed_i128(b.data()) {
                    Some(v) => format_decimal_i128(v, scale),
                    None => hex::encode(b.data()),
                }
            } else if is_string_column(col) {
                String::from_utf8_lossy(b.data()).into_owned()
            } else {
                hex::encode(b.data())
            };
            (s.clone(), Value::String(s))
        }
        Field::Date(days) => {
            let s = format_date(*days);
            (s.clone(), Value::String(s))
        }
        Field::TimeMillis(v) => {
            let s = format_time(i64::from(*v), 1_000, 3);
            (s.clone(), Value::String(s))
        }
        Field::TimeMicros(v) => {
            let s = format_time(*v, 1_000_000, 6);
            (s.clone(), Value::String(s))
        }
        Field::TimestampMillis(v) => {
            let is_utc = column_timestamp_type(col).is_some_and(|(_, _, u)| u);
            let s = format_timestamp(*v, 1_000, 3, is_utc);
            (s.clone(), Value::String(s))
        }
        Field::TimestampMicros(v) => {
            let is_utc = column_timestamp_type(col).is_some_and(|(_, _, u)| u);
            let s = format_timestamp(*v, 1_000_000, 6, is_utc);
            (s.clone(), Value::String(s))
        }
        other => {
            let s = other.to_string();
            (s.clone(), Value::String(s))
        }
    }
}

fn float_cell(v: f64) -> (String, Value) {
    let s = v.to_string();
    match serde_json::Number::from_f64(v) {
        Some(num) => (s, Value::Number(num)),
        None => (s.clone(), Value::String(s)),
    }
}

fn format_decimal_field(dec: &Decimal) -> String {
    match decode_be_signed_i128(dec.data()) {
        Some(v) => format_decimal_i128(v, dec.scale()),
        None => hex::encode(dec.data()),
    }
}

fn decode_be_signed_i128(bytes: &[u8]) -> Option<i128> {
    if bytes.is_empty() || bytes.len() > 16 {
        return None;
    }
    let fill = if bytes[0] & 0x80 != 0 { 0xff } else { 0x00 };
    let mut buf = [fill; 16];
    buf[16 - bytes.len()..].copy_from_slice(bytes);
    Some(i128::from_be_bytes(buf))
}

fn format_decimal_i128(value: i128, scale: i32) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let sign = if negative { "-" } else { "" };
    if scale <= 0 {
        let zeros = "0".repeat(scale.unsigned_abs() as usize);
        return format!("{sign}{digits}{zeros}");
    }
    let scale = scale as usize;
    if digits.len() <= scale {
        let pad = "0".repeat(scale - digits.len());
        format!("{sign}0.{pad}{digits}")
    } else {
        let split = digits.len() - scale;
        format!("{sign}{}.{}", &digits[..split], &digits[split..])
    }
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

fn format_date(days: i32) -> String {
    let (year, month, day) = civil_from_days(i64::from(days));
    format!("{year:04}-{month:02}-{day:02}")
}

fn format_time(value: i64, scale: i128, frac_width: usize) -> String {
    let v = i128::from(value);
    let total_secs = v.div_euclid(scale);
    let frac = v.rem_euclid(scale) as u64;
    let hour = total_secs / 3_600;
    let min = (total_secs % 3_600) / 60;
    let sec = total_secs % 60;
    if frac == 0 {
        format!("{hour:02}:{min:02}:{sec:02}")
    } else {
        format!("{hour:02}:{min:02}:{sec:02}.{frac:0frac_width$}")
    }
}

fn format_timestamp(value: i64, scale: i128, frac_width: usize, is_utc: bool) -> String {
    let v = i128::from(value);
    let total_secs = v.div_euclid(scale);
    let frac = v.rem_euclid(scale) as u64;
    let days = total_secs.div_euclid(86_400) as i64;
    let secs_of_day = total_secs.rem_euclid(86_400) as u64;
    let hour = secs_of_day / 3_600;
    let min = (secs_of_day % 3_600) / 60;
    let sec = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    let suffix = if is_utc { "Z" } else { "" };
    if frac == 0 {
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}{suffix}")
    } else {
        format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{frac:0frac_width$}{suffix}"
        )
    }
}
