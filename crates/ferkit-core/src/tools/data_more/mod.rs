//! Additional structured data, markup, and code formatting tools:
//! - `json-diff` (Two-pane semantic JSON diff & RFC 6902 JSON Patch generator)
//! - `json-schema-validate` (Two-pane JSON Schema Draft 2020-12 / Draft-07 validator)
//! - `html-to-markdown` (HTML -> clean GFM Markdown converter)
//! - `code-format` (Offline CSS / HTML / JavaScript formatter & minifier)
//! - `table-convert` (JSON / CSV / TSV / Markdown table <-> Markdown / ASCII / Unicode / HTML / JSON)

mod code_format;
mod html_to_markdown;
pub(crate) mod json_diff;
mod json_schema_validate;
mod table_convert;

pub use code_format::CodeFormatTool;
pub use html_to_markdown::HtmlToMarkdownTool;
pub use json_diff::JsonDiffTool;
pub use json_schema_validate::JsonSchemaValidateTool;
pub use table_convert::TableConvertTool;
