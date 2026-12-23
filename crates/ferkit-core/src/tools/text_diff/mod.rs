//! Text, diff, regex, NLP, CJK & LLM token tools.

pub mod cjk_text;
pub mod code_diff;
pub mod diff;
pub mod file_compare;
pub mod glob_test;
pub mod list_compare;
pub mod list_convert;
pub mod llm_token;
pub mod log_parse;
pub mod regex_tool;
pub mod text_clean;
pub mod text_extract;
pub mod text_ops;
pub mod text_similarity;
pub mod unicode_inspect;

pub use cjk_text::CjkTextTool;
pub use code_diff::CodeDiffTool;
pub use diff::TextDiffTool;
pub use file_compare::FileCompareTool;
pub use glob_test::GlobTestTool;
pub use list_compare::ListCompareTool;
pub use list_convert::ListConvertTool;
pub use llm_token::LlmTokenTool;
pub use log_parse::LogParseTool;
pub use regex_tool::RegexTestTool;
pub use text_clean::TextCleanTool;
pub use text_extract::TextExtractTool;
pub use text_ops::CaseConvertTool;
pub use text_ops::LineToolsTool;
pub use text_ops::SlugifyTool;
pub use text_ops::TextStatsTool;
pub use text_similarity::TextSimilarityTool;
pub use unicode_inspect::UnicodeInspectTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(diff::TextDiffTool);
    registry.register(text_similarity::TextSimilarityTool);
    registry.register(regex_tool::RegexTestTool);
    registry.register(glob_test::GlobTestTool);
    registry.register(log_parse::LogParseTool);
    registry.register(text_ops::CaseConvertTool);
    registry.register(text_ops::SlugifyTool);
    registry.register(text_ops::LineToolsTool);
    registry.register(text_ops::TextStatsTool);
    registry.register(cjk_text::CjkTextTool);
    registry.register(llm_token::LlmTokenTool);
    registry.register(list_compare::ListCompareTool);
    registry.register(list_convert::ListConvertTool);
    registry.register(text_extract::TextExtractTool);
    registry.register(text_clean::TextCleanTool);
    registry.register(unicode_inspect::UnicodeInspectTool);
    registry.register(file_compare::FileCompareTool);
    registry.register(code_diff::CodeDiffTool);
}
