//! Built-in atomic tools registered into `ToolRegistry` (112 tools across 8 categories).

pub mod codec;
pub mod codec_extra;
pub mod codec_more;
pub mod codec_pro;
pub mod convert;
pub mod crypto_more;
pub mod data_extra;
pub mod data_more;
pub mod data_pro;
pub mod dev_pro;
pub mod dev_utils;
pub mod diff;
pub mod gen_pro;
pub mod hash_gen;
pub mod json;
pub mod jwt;
pub mod media_more;
pub mod network;
pub mod network_pro;
pub mod ops_more;
pub mod regex_tool;
pub mod security_extra;
pub mod security_pro;
pub mod text_more;
pub mod text_pro;
pub mod time;
pub mod time_pro;
pub mod web_text_extra;

use crate::registry::ToolRegistry;

/// Registers the complete 112-tool offline developer toolbox into `registry`.
pub fn register_builtin_tools(registry: &mut ToolRegistry) {
    // 1. JSON & Data Formats (15)
    registry.register(json::JsonFormatTool);
    registry.register(json::JsonQueryTool);
    registry.register(data_pro::JsonPathTool);
    registry.register(data_pro::JsonRepairTool);
    registry.register(data_pro::JsonFlattenTool);
    registry.register(data_pro::JsonPatchApplyTool);
    registry.register(convert::DataConvertTool);
    registry.register(data_extra::BinaryCodecTool);
    registry.register(data_extra::JsonSchemaGenTool);
    registry.register(data_extra::EnvConvertTool);
    registry.register(data_more::JsonDiffTool);
    registry.register(data_more::JsonSchemaValidateTool);
    registry.register(data_more::TableConvertTool);
    registry.register(data_pro::PhpSerializeTool);
    registry.register(data_pro::I18nConvertTool);

    // 2. Auth, Hashing & Certificates (17)
    registry.register(network::X509DecodeTool);
    registry.register(security_pro::Asn1DecodeTool);
    registry.register(security_pro::SshKeyTool);
    registry.register(jwt::JwtDecodeTool);
    registry.register(security_extra::JwtSignTool);
    registry.register(security_pro::SamlDecodeTool);
    registry.register(security_pro::OauthPkceTool);
    registry.register(security_pro::SecretScanTool);
    registry.register(hash_gen::HashTool);
    registry.register(security_extra::PasswordHashTool);
    registry.register(security_extra::AesGcmTool);
    registry.register(security_extra::TotpTool);
    registry.register(security_extra::WebhookVerifyTool);
    registry.register(crypto_more::KeygenTool);
    registry.register(crypto_more::PemJwkTool);
    registry.register(crypto_more::BasicAuthTool);
    registry.register(crypto_more::KdfDeriveTool);

    // 3. Encoders, Compression & Escapes (20)
    registry.register(codec_extra::GzipDecompressTool);
    registry.register(codec_extra::GzipCompressTool);
    registry.register(codec::Base64EncodeTool);
    registry.register(codec::Base64DecodeTool);
    registry.register(codec::UrlEncodeTool);
    registry.register(codec::UrlDecodeTool);
    registry.register(codec::HexEncodeTool);
    registry.register(codec::HexDecodeTool);
    registry.register(codec_extra::HtmlEncodeTool);
    registry.register(codec_extra::HtmlDecodeTool);
    registry.register(codec_extra::UnicodeEscapeTool);
    registry.register(codec_extra::UnicodeUnescapeTool);
    registry.register(codec_extra::StringEscapeTool);
    registry.register(codec_more::BaseCodecTool);
    registry.register(codec_more::TextBinaryTool);
    registry.register(codec_more::ClassicCipherTool);
    registry.register(codec_more::PunycodeQpTool);
    registry.register(codec_pro::ByteCodecTool);
    registry.register(codec_pro::EmailInspectTool);
    registry.register(codec_pro::CookieParseTool);

    // 4. Network, URL & HTTP (13)
    registry.register(network::CurlParseTool);
    registry.register(network::UrlParseTool);
    registry.register(network_pro::UrlBuildTool);
    registry.register(network::IpCidrTool);
    registry.register(network_pro::IpSubnetSplitTool);
    registry.register(network::HttpStatusTool);
    registry.register(web_text_extra::HttpHeadersTool);
    registry.register(web_text_extra::UserAgentTool);
    registry.register(codec_more::UrlDefangTool);
    registry.register(ops_more::NetLookupTool);
    registry.register(network_pro::HarSanitizeTool);
    registry.register(network_pro::DbConnStrTool);
    registry.register(network_pro::DnsRecordsTool);

    // 5. Text, Regex & Diff (15)
    registry.register(diff::TextDiffTool);
    registry.register(text_pro::TextSimilarityTool);
    registry.register(regex_tool::RegexTestTool);
    registry.register(text_pro::GlobTestTool);
    registry.register(text_pro::LogParseTool);
    registry.register(dev_utils::CaseConvertTool);
    registry.register(dev_utils::SlugifyTool);
    registry.register(dev_utils::LineToolsTool);
    registry.register(dev_utils::TextStatsTool);
    registry.register(text_pro::CjkTextTool);
    registry.register(text_pro::LlmTokenTool);
    registry.register(text_more::ListCompareTool);
    registry.register(text_more::ListConvertTool);
    registry.register(text_more::TextExtractTool);
    registry.register(text_more::TextCleanTool);

    // 6. SQL, XML, Markdown, Code & Reference (15)
    registry.register(dev_utils::SqlFormatTool);
    registry.register(dev_pro::SqlBindTool);
    registry.register(dev_utils::XmlFormatTool);
    registry.register(web_text_extra::MarkdownHtmlTool);
    registry.register(data_more::HtmlToMarkdownTool);
    registry.register(dev_pro::SvgJsxTool);
    registry.register(data_more::CodeFormatTool);
    registry.register(dev_pro::SemverTool);
    registry.register(dev_pro::EnvDiffTool);
    registry.register(ops_more::DockerComposeTool);
    registry.register(dev_utils::ColorConvertTool);
    registry.register(dev_utils::NumberBaseTool);
    registry.register(dev_utils::ChmodCalcTool);
    registry.register(ops_more::MathBitwiseTool);
    registry.register(ops_more::CheatsheetTool);

    // 7. Time & Cron (5)
    registry.register(time::TimestampTool);
    registry.register(time_pro::TimezoneConvertTool);
    registry.register(time::CronExplainTool);
    registry.register(time_pro::DurationSlaTool);
    registry.register(time_pro::IcalTool);

    // 8. IDs, QR, Media & Generators (12)
    registry.register(hash_gen::IdGenTool);
    registry.register(ops_more::IdInspectTool);
    registry.register(crypto_more::PasswordGenTool);
    registry.register(data_extra::QrGenerateTool);
    registry.register(media_more::QrDecodeTool);
    registry.register(media_more::BarcodeGenTool);
    registry.register(media_more::SvgPlaceholderTool);
    registry.register(media_more::ImageInspectTool);
    registry.register(gen_pro::AsciiTreeTool);
    registry.register(gen_pro::GitignoreGenTool);
    registry.register(gen_pro::MetaTagsTool);
    registry.register(web_text_extra::LoremGenTool);
}
