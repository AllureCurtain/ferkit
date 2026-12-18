//! Extended Codec & Protocol tools (`codec_pro`):
//! - `byte-codec`: Protobuf Varint / ZigZag, Base45 (RFC 9285), C/Rust/Python byte literals & Data URI inspector
//! - `email-inspect`: Raw RFC 5322 `.eml` email header / MIME parser & address normalizer
//! - `cookie-parse`: HTTP `Cookie` / `Set-Cookie` parser, security auditor & builder

pub mod byte_codec;
pub mod cookie_parse;
pub mod email_inspect;

pub use byte_codec::ByteCodecTool;
pub use cookie_parse::CookieParseTool;
pub use email_inspect::EmailInspectTool;
