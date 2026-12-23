//! JSON & data format tools (JSON, YAML, TOML, CSV, schema, tables).

pub mod binary_codec;
pub mod convert;
pub mod env_convert;
pub mod i18n_convert;
pub mod json;
pub mod json_diff;
pub mod json_flatten;
pub mod json_mock;
pub mod json_patch_apply;
pub mod json_path;
pub mod json_repair;
pub mod json_schema_validate;
pub mod json_tree;
pub mod jsonl_convert;
pub mod php_serialize;
pub mod schema_gen;
pub mod table_convert;
pub mod yaml_diff;

pub use binary_codec::BinaryCodecTool;
pub use convert::DataConvertTool;
pub use env_convert::EnvConvertTool;
pub use i18n_convert::I18nConvertTool;
pub use json::JsonFormatTool;
pub use json::JsonQueryTool;
pub use json_diff::JsonDiffTool;
pub use json_flatten::JsonFlattenTool;
pub use json_mock::JsonMockTool;
pub use json_patch_apply::JsonPatchApplyTool;
pub use json_path::JsonPathTool;
pub use json_repair::JsonRepairTool;
pub use json_schema_validate::JsonSchemaValidateTool;
pub use json_tree::JsonTreeTool;
pub use jsonl_convert::JsonlConvertTool;
pub use php_serialize::PhpSerializeTool;
pub use schema_gen::JsonSchemaGenTool;
pub use table_convert::TableConvertTool;
pub use yaml_diff::YamlDiffTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(json::JsonFormatTool);
    registry.register(json::JsonQueryTool);
    registry.register(json_path::JsonPathTool);
    registry.register(json_repair::JsonRepairTool);
    registry.register(json_flatten::JsonFlattenTool);
    registry.register(json_patch_apply::JsonPatchApplyTool);
    registry.register(convert::DataConvertTool);
    registry.register(binary_codec::BinaryCodecTool);
    registry.register(schema_gen::JsonSchemaGenTool);
    registry.register(env_convert::EnvConvertTool);
    registry.register(json_diff::JsonDiffTool);
    registry.register(json_schema_validate::JsonSchemaValidateTool);
    registry.register(table_convert::TableConvertTool);
    registry.register(php_serialize::PhpSerializeTool);
    registry.register(i18n_convert::I18nConvertTool);
    registry.register(jsonl_convert::JsonlConvertTool);
    registry.register(json_tree::JsonTreeTool);
    registry.register(json_mock::JsonMockTool);
    registry.register(yaml_diff::YamlDiffTool);
}
