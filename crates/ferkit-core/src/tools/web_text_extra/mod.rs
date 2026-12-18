//! Web inspection, Markdown publishing, and mock data generation tools:
//! - `http-headers` (Raw HTTP header parser, `Set-Cookie` inspector & OWASP security header auditor)
//! - `user-agent` (Browser, engine, OS, architecture & bot/crawler User-Agent analyzer)
//! - `markdown-html` (GFM Markdown -> sanitized HTML / GitHub-style TOC / plain text extractor)
//! - `lorem-gen` (Developer placeholder prose & realistic mock JSON user datasets)

mod http_headers;
mod lorem;
mod markdown;
mod user_agent;

pub use http_headers::HttpHeadersTool;
pub use lorem::LoremGenTool;
pub use markdown::MarkdownHtmlTool;
pub use user_agent::UserAgentTool;
