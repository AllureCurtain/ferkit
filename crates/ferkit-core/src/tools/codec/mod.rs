//! Encoders, compression, escapes & protocol parsers.

pub mod base_codec;
pub mod byte_codec;
pub mod charset_convert;
pub mod classic_cipher;
pub mod codec_extra;
pub mod cookie_parse;
pub mod email_inspect;
pub mod punycode_qp;
pub mod standard_codecs;
pub mod text_binary;

pub use base_codec::BaseCodecTool;
pub use byte_codec::ByteCodecTool;
pub use charset_convert::CharsetConvertTool;
pub use classic_cipher::ClassicCipherTool;
pub use codec_extra::GzipCompressTool;
pub use codec_extra::GzipDecompressTool;
pub use codec_extra::HtmlDecodeTool;
pub use codec_extra::HtmlEncodeTool;
pub use codec_extra::StringEscapeTool;
pub use codec_extra::UnicodeEscapeTool;
pub use codec_extra::UnicodeUnescapeTool;
pub use cookie_parse::CookieParseTool;
pub use email_inspect::EmailInspectTool;
pub use punycode_qp::PunycodeQpTool;
pub use standard_codecs::Base64DecodeTool;
pub use standard_codecs::Base64EncodeTool;
pub use standard_codecs::HexDecodeTool;
pub use standard_codecs::HexEncodeTool;
pub use standard_codecs::UrlDecodeTool;
pub use standard_codecs::UrlEncodeTool;
pub use text_binary::TextBinaryTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(codec_extra::GzipDecompressTool);
    registry.register(codec_extra::GzipCompressTool);
    registry.register(standard_codecs::Base64EncodeTool);
    registry.register(standard_codecs::Base64DecodeTool);
    registry.register(standard_codecs::UrlEncodeTool);
    registry.register(standard_codecs::UrlDecodeTool);
    registry.register(standard_codecs::HexEncodeTool);
    registry.register(standard_codecs::HexDecodeTool);
    registry.register(codec_extra::HtmlEncodeTool);
    registry.register(codec_extra::HtmlDecodeTool);
    registry.register(codec_extra::UnicodeEscapeTool);
    registry.register(codec_extra::UnicodeUnescapeTool);
    registry.register(codec_extra::StringEscapeTool);
    registry.register(base_codec::BaseCodecTool);
    registry.register(text_binary::TextBinaryTool);
    registry.register(classic_cipher::ClassicCipherTool);
    registry.register(punycode_qp::PunycodeQpTool);
    registry.register(byte_codec::ByteCodecTool);
    registry.register(email_inspect::EmailInspectTool);
    registry.register(cookie_parse::CookieParseTool);
    registry.register(charset_convert::CharsetConvertTool);
}
