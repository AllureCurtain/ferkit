//! Advanced Text, Logs, NLP & LLM tools (`text_pro`):
//! - `glob-test`: Glob & `.gitignore` path pattern matcher
//! - `log-parse`: Nginx/Apache access log, Logfmt & NDJSON parser and analytics
//! - `text-similarity`: Multi-metric text distance & similarity analyzer (two-pane)
//! - `cjk-text`: CJK / Chinese developer text toolkit (full/half width, spacing, RMB uppercase, SC<->TC)
//! - `llm-token`: Offline LLM token estimator, cost calculator & context-budget chunker

pub mod cjk_text;
pub mod glob_test;
pub mod llm_token;
pub mod log_parse;
pub mod text_similarity;

pub use cjk_text::CjkTextTool;
pub use glob_test::GlobTestTool;
pub use llm_token::LlmTokenTool;
pub use log_parse::LogParseTool;
pub use text_similarity::TextSimilarityTool;
