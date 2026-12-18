//! Advanced JSON & Data tools (`data_pro`):
//! - `json-repair`: Broken JSON / JSON5 / LLM output repair
//! - `json-flatten`: JSON flattener, unflattener, and payload size analyzer
//! - `json-patch-apply`: RFC 6902 JSON Patch & RFC 7396 Merge Patch applier
//! - `json-path`: JSONPath evaluator & path explorer
//! - `php-serialize`: PHP `serialize()` & PHP array literal <-> JSON converter
//! - `i18n-convert`: Android `strings.xml` <-> iOS `Localizable.strings` <-> Gettext `.po` <-> JSON

pub mod i18n_convert;
pub mod json_flatten;
pub mod json_patch_apply;
pub mod json_path;
pub mod json_repair;
pub mod php_serialize;

pub use i18n_convert::I18nConvertTool;
pub use json_flatten::JsonFlattenTool;
pub use json_patch_apply::JsonPatchApplyTool;
pub use json_path::JsonPathTool;
pub use json_repair::JsonRepairTool;
pub use php_serialize::PhpSerializeTool;
