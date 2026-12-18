//! Binary serialization codecs, type/schema inference, `.env` converters, and QR generators:
//! - `binary-codec` (MessagePack / CBOR <-> JSON + schema-less Protobuf Wire-Format decoder)
//! - `json-schema-gen` (Infer Rust `serde` structs, TypeScript `interface`s, or JSON Schema Draft 2020-12)
//! - `env-convert` (`.env` <-> JSON / YAML / Shell `export` / Docker `--env` with secret redaction)
//! - `qr-generate` (Unicode half-block `Dense1x2` & SVG QR generator + Wi-Fi join QR builder)

mod binary_codec;
mod env_convert;
mod qr;
mod schema_gen;

pub use binary_codec::BinaryCodecTool;
pub use env_convert::EnvConvertTool;
pub use qr::QrGenerateTool;
pub use schema_gen::JsonSchemaGenTool;
