//! Offline table operations. Column selection accepts JSON arrays or comma-separated names.
mod combine;
mod excel;
mod fixed;
#[cfg(feature = "parquet-viewer")]
mod parquet_file;
mod query;
mod rows;
mod stats;

use crate::tools::table::{render_delimited, render_json, TableData};
use crate::{
    CancellationToken, Confidence, OptionSpec, Tool, ToolCategory, ToolError, ToolInput,
    ToolOptions, ToolOutput, ToolRegistry, ToolResult, ToolSample,
};
use rows::{columns, read_pair, read_table};
use serde_json::{json, Value};

struct TableTool {
    id: &'static str,
    name: &'static str,
    summary: &'static str,
    keywords: &'static [&'static str],
    sample: fn() -> Option<ToolSample>,
    run: fn(&ToolInput, &ToolOptions, &CancellationToken) -> ToolResult<ToolOutput>,
}
impl Tool for TableTool {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &'static str {
        self.name
    }
    fn summary(&self) -> &'static str {
        self.summary
    }
    fn category(&self) -> ToolCategory {
        ToolCategory::TableData
    }
    fn keywords(&self) -> &'static [&'static str] {
        self.keywords
    }
    fn is_two_pane(&self) -> bool {
        matches!(self.id, "csv-join" | "csv-diff")
    }
    fn accepts_binary_input(&self) -> bool {
        matches!(self.id, "excel-convert" | "parquet-viewer")
    }
    fn supports_streaming_stdin(&self) -> bool {
        self.id == "csv-query"
    }
    fn detect_bytes(&self, header: &[u8]) -> Confidence {
        match self.id {
            "parquet-viewer" if header.starts_with(b"PAR1") => Confidence::new(0.96),
            "excel-convert" => {
                if header.starts_with(b"PK\x03\x04")
                    && (header.windows(3).any(|w| w == b"xl/")
                        || header.windows(24).any(|w| w == b"opendocument.spreadsheet"))
                {
                    Confidence::new(0.95)
                } else if header.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
                    Confidence::new(0.88)
                } else {
                    Confidence::NONE
                }
            }
            _ => Confidence::NONE,
        }
    }
    fn sample_input(&self) -> Option<ToolSample> {
        (self.sample)()
    }
    fn execute(
        &self,
        input: &ToolInput,
        options: &ToolOptions,
        cancel: &CancellationToken,
    ) -> ToolResult<ToolOutput> {
        cancel.check()?;
        (self.run)(input, options, cancel)
    }
    fn output_extension(&self, o: &ToolOptions) -> &'static str {
        match self.id {
            "csv-stats" | "data-profile" | "csv-diff" => "json",
            "excel-convert" => match o.get_str("to", "csv") {
                "xlsx" => "xlsx",
                "ods" => "ods",
                "json" => "json",
                _ => "csv",
            },
            "parquet-viewer" => match o.get_str("output", "jsonl") {
                "csv" => "csv",
                "jsonl" => "jsonl",
                _ => "json",
            },
            "fixed-width" if o.get_str("direction", "") == "encode" => "txt",
            _ => "csv",
        }
    }
    fn options_schema(&self) -> Vec<OptionSpec> {
        let mut opts = Vec::new();
        if !matches!(self.id, "parquet-viewer" | "excel-convert" | "fixed-width") {
            opts.push(OptionSpec::select_opt(
                "delimiter",
                "Delimiter",
                "Input field separator",
                vec!["auto", "comma", "tab", "semicolon", "pipe"],
                "auto",
            ));
            opts.push(OptionSpec::bool_opt(
                "header",
                "Header Row",
                "Treat the first row as column names",
                true,
            ));
        }
        if matches!(self.id, "csv-join" | "csv-diff" | "data-dedup") {
            opts.push(OptionSpec::text_opt(
                "keys",
                "Key Columns",
                "Names or one-based numbers, e.g. [1,2]",
                "[1]",
            ));
        }
        if matches!(self.id, "csv-query" | "parquet-viewer") {
            opts.push(OptionSpec::text_opt(
                "select",
                "Select Columns",
                "Column names or one-based indices, empty for all",
                "",
            ));
            opts.push(OptionSpec::int_opt(
                "offset",
                "Offset",
                "Rows to skip",
                0,
                Some(0),
                None,
            ));
            opts.push(OptionSpec::int_opt(
                "limit",
                "Limit",
                "Maximum rows, 0 for all",
                if self.id == "parquet-viewer" { 100 } else { 0 },
                Some(0),
                None,
            ));
        }
        if matches!(self.id, "parquet-viewer" | "excel-convert") {
            opts.push(OptionSpec::select_opt(
                "input_encoding",
                "Input Encoding",
                "Use a file, a data URI or the previous attachment",
                vec!["auto", "data-uri", "previous-binary"],
                "auto",
            ));
        }
        match self.id {
            "csv-query" => opts.extend([
                OptionSpec::text_opt(
                    "filter",
                    "Filter",
                    r#"["amount",">",2] or nested {"all":[...]} / {"any":[...]}"#,
                    "",
                ),
                OptionSpec::text_opt(
                    "sort",
                    "Sort Columns",
                    "Comma-separated keys, prefix descending keys with -",
                    "",
                ),
            ]),
            "csv-join" => opts.extend([
                OptionSpec::select_opt(
                    "join",
                    "Join Type",
                    "Rows to retain",
                    vec!["inner", "left", "full"],
                    "inner",
                ),
                OptionSpec::text_opt(
                    "right_keys",
                    "Right Keys",
                    "Defaults to the same columns as the left input",
                    "",
                ),
            ]),
            "csv-diff" => opts.push(OptionSpec::text_opt(
                "ignore_columns",
                "Ignore Columns",
                "Skip these fields during comparison",
                "",
            )),
            "csv-pivot" => opts.extend([
                OptionSpec::select_opt(
                    "direction",
                    "Direction",
                    "Pivot or unpivot",
                    vec!["pivot", "unpivot"],
                    "pivot",
                ),
                OptionSpec::text_opt("rows", "Row Keys", "Grouping columns", "[1]"),
                OptionSpec::text_opt(
                    "column",
                    "Column Key",
                    "Values used for new column names",
                    "2",
                ),
                OptionSpec::text_opt("value", "Value Column", "Column to aggregate", "3"),
                OptionSpec::select_opt(
                    "aggregate",
                    "Aggregate",
                    "Aggregation function",
                    vec!["sum", "count", "mean", "min", "max"],
                    "sum",
                ),
            ]),
            "data-dedup" => opts.push(OptionSpec::select_opt(
                "keep",
                "Keep",
                "Choose records within each key group",
                vec!["first", "last", "duplicates"],
                "first",
            )),
            "fixed-width" => opts.extend([
                OptionSpec::select_opt(
                    "direction",
                    "Direction",
                    "Decode to CSV or encode fixed-width text",
                    vec!["decode", "encode"],
                    "decode",
                ),
                OptionSpec::text_opt(
                    "widths",
                    "Field Widths",
                    "Positive widths including padding",
                    "[4,8]",
                ),
                OptionSpec::select_opt(
                    "unit",
                    "Unit",
                    "How to measure each field",
                    vec!["bytes", "chars", "display"],
                    "display",
                ),
            ]),
            "excel-convert" => opts.extend([
                OptionSpec::text_opt("sheet", "Worksheet", "Sheet name or one-based index", ""),
                OptionSpec::text_opt("range", "Cell Range", "Inclusive A1 range, e.g. B2:D10", ""),
                OptionSpec::bool_opt(
                    "formulas",
                    "Show Formulas",
                    "Read formula text in place of cached results",
                    false,
                ),
                OptionSpec::select_opt(
                    "to",
                    "Output Format",
                    "Export format",
                    vec!["csv", "json", "xlsx", "ods"],
                    "csv",
                ),
            ]),
            "parquet-viewer" => opts.extend([
                OptionSpec::text_opt(
                    "row_groups",
                    "Row Groups",
                    "One-based row group numbers, empty for all",
                    "",
                ),
                OptionSpec::select_opt(
                    "output",
                    "Output Format",
                    "Show schema, JSON Lines or CSV",
                    vec!["schema", "jsonl", "csv"],
                    "jsonl",
                ),
            ]),
            _ => {}
        }
        opts
    }
}
fn invalid(e: impl std::fmt::Display) -> ToolError {
    ToolError::InvalidInput(e.to_string())
}
fn report(data: Value) -> ToolResult<ToolOutput> {
    Ok(ToolOutput::with_structured(
        serde_json::to_string_pretty(&data).map_err(invalid)?,
        data,
    ))
}
fn csv_output(table: TableData) -> ToolResult<ToolOutput> {
    Ok(ToolOutput::with_structured(
        render_delimited(&table, b',')?,
        json!({"headers":table.headers,"rows":table.rows.len(),"format":"csv"}),
    ))
}
fn file_data(input: &ToolInput, o: &ToolOptions) -> ToolResult<Vec<u8>> {
    let bytes = input.try_to_bytes()?;
    if bytes.starts_with(b"data:") || o.get_str("input_encoding", "") == "data-uri" {
        let (_, payload) =
            super::util::strip_data_uri(std::str::from_utf8(&bytes).map_err(invalid)?.trim())
                .ok_or_else(|| invalid("Expected a base64 data URI"))?;
        return super::util::decode_base64_auto(payload).map_err(invalid);
    }
    Ok(bytes)
}
pub fn register(registry: &mut ToolRegistry) {
    registry.register(TableTool {
        id: "csv-query",
        name: "CSV Query",
        summary: "Filter, select, sort and page rows",
        keywords: &["csv", "filter", "order", "select"],
        sample: || Some(ToolSample::single("id,amount\n001,10\n002,2")),
        run: query::query,
    });
    registry.register(TableTool {
        id: "csv-stats",
        name: "CSV Statistics",
        summary: "Compute column distributions and numerical statistics",
        keywords: &["statistics", "mean", "variance", "frequency"],
        sample: || Some(ToolSample::single("id,amount\n001,10\n002,2\n003,")),
        run: stats::stats,
    });
    registry.register(TableTool {
        id: "csv-join",
        name: "CSV Join",
        summary: "Join two tables on one or more columns",
        keywords: &["inner", "left", "full", "join"],
        sample: || {
            Some(ToolSample::pair(
                "id,name\n1,Ada\n2,Bob",
                "id,city\n2,Paris\n3,Rome",
            ))
        },
        run: combine::join,
    });
    registry.register(TableTool {
        id: "csv-diff",
        name: "CSV Diff",
        summary: "Compare tables by key and report field changes",
        keywords: &["diff", "compare", "keys"],
        sample: || {
            Some(ToolSample::pair(
                "id,name\n1,Ada\n2,Bob",
                "id,name\n2,Bo\n1,Ada",
            ))
        },
        run: combine::diff,
    });
    registry.register(TableTool {
        id: "csv-pivot",
        name: "CSV Pivot",
        summary: "Aggregate or unpivot a table",
        keywords: &["pivot", "group", "sum"],
        sample: || Some(ToolSample::single("group,month,amount\nA,Jan,2\nA,Jan,3")),
        run: combine::pivot,
    });
    registry.register(TableTool {
        id: "excel-convert",
        name: "Excel Converter",
        summary: "Convert a worksheet or delimited text to CSV, JSON, XLSX or ODS",
        keywords: &["excel", "ods", "xls", "xlsx", "sheet"],
        sample: || Some(ToolSample::single("id,name\n001,Ada\n002,Bob")),
        run: excel::convert,
    });
    #[cfg(feature = "parquet-viewer")]
    registry.register(TableTool {
        id: "parquet-viewer",
        name: "Parquet Viewer",
        summary: "Inspect schema, project columns and export selected row groups",
        keywords: &["arrow", "parquet", "schema"],
        sample: parquet_file::sample,
        run: parquet_file::view,
    });
    registry.register(TableTool {
        id: "data-dedup",
        name: "Remove Duplicates",
        summary: "Keep the first, last or all repeated records by key",
        keywords: &["duplicates", "unique", "rows"],
        sample: || Some(ToolSample::single("id,name\n1,Ada\n2,Bob\n1,Alice")),
        run: combine::dedup,
    });
    registry.register(TableTool {
        id: "fixed-width",
        name: "Fixed Width",
        summary: "Convert fixed-width text and CSV by bytes, characters or display width",
        keywords: &["width", "padding", "columns"],
        sample: || {
            Some(ToolSample::single(
                "id  name    \n001 Ada     \n002 Bob     ",
            ))
        },
        run: fixed::convert,
    });
    registry.register(TableTool {
        id: "data-profile",
        name: "Data Profile",
        summary: "Infer types and flag duplicates, missing values and outliers",
        keywords: &["outlier", "data", "quality", "iqr"],
        sample: || Some(ToolSample::single("x,y\n1,A\n2,B\n2,B\n3,C\n100,D")),
        run: stats::profile,
    });
}
