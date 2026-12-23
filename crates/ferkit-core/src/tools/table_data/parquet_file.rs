use super::*;
use arrow_array::{Array, ArrayRef, Int32Array, RecordBatch, StringArray};
use arrow_cast::display::array_value_to_string;
use parquet::arrow::{arrow_reader::ParquetRecordBatchReaderBuilder, ArrowWriter, ProjectionMask};
use parquet::file::reader::ChunkReader;
use std::sync::Arc;

pub(super) fn sample() -> Option<ToolSample> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let batch = RecordBatch::try_from_iter([
        ("id", Arc::new(Int32Array::from(vec![1, 2])) as ArrayRef),
        (
            "name",
            Arc::new(StringArray::from(vec!["Ada", "Bob"])) as ArrayRef,
        ),
    ])
    .ok()?;
    let mut writer = ArrowWriter::try_new(Vec::new(), batch.schema(), None).ok()?;
    writer.write(&batch).ok()?;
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
    let mut reader = ParquetRecordBatchReaderBuilder::try_new(input).map_err(invalid)?;
    let schema = reader.schema().clone();
    let names = schema
        .fields()
        .iter()
        .map(|f| f.name().clone())
        .collect::<Vec<_>>();
    let selected = columns(&names, o.get_str("select", ""))?;
    let headers = rows::project(&names, &selected);
    let fields=schema.fields().iter().map(|f|json!({"name":f.name(),"type":f.data_type().to_string(),"nullable":f.is_nullable()})).collect::<Vec<_>>();
    let groups = reader
        .metadata()
        .row_groups()
        .iter()
        .enumerate()
        .map(|(i, g)| json!({"index":i+1,"rows":g.num_rows(),"bytes":g.total_byte_size()}))
        .collect::<Vec<_>>();
    let format = o.get_str("output", "jsonl");
    let mut info = json!({"schema":fields,"row_groups":groups,"total_rows":reader.metadata().file_metadata().num_rows(),"headers":headers,"format":format});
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
    if !group_indices.is_empty() {
        reader = reader.with_row_groups(group_indices);
    }
    let mask = ProjectionMask::roots(reader.parquet_schema(), selected);
    reader = reader
        .with_projection(mask)
        .with_offset(o.get_i64("offset", 0) as usize);
    let limit = o.get_i64("limit", 100);
    if limit > 0 {
        reader = reader.with_limit(limit as usize);
    }
    let mut writer = csv::Writer::from_writer(Vec::new());
    let mut text = String::new();
    let mut count = 0;
    if format == "csv" {
        writer.write_record(&headers).map_err(invalid)?;
    }
    for batch in reader.build().map_err(invalid)? {
        cancel.check()?;
        let batch = batch.map_err(invalid)?;
        let arrays = headers
            .iter()
            .map(|name| {
                batch
                    .column_by_name(name)
                    .ok_or_else(|| invalid(format!("Missing column {name}")))
            })
            .collect::<ToolResult<Vec<_>>>()?;
        for i in 0..batch.num_rows() {
            cancel.check()?;
            let mut obj = serde_json::Map::new();
            for (name, &array) in headers.iter().zip(&arrays) {
                let cell = array_value_to_string(array, i).map_err(invalid)?;
                if format == "csv" {
                    writer.write_field(&cell).map_err(invalid)?;
                    continue;
                }
                // Keep exact decimals and timestamps as strings. Arrow's formatter preserves units.
                let ty = array.data_type();
                let value = if array.is_null(i) {
                    Value::Null
                } else if ty.is_integer()
                    || ty.is_floating()
                    || array.as_any().is::<arrow_array::BooleanArray>()
                {
                    serde_json::from_str(&cell).unwrap_or(Value::String(cell))
                } else {
                    Value::String(cell)
                };
                obj.insert(name.clone(), value);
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
