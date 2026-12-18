//! Additional encoding, cipher, and URL safety tools:
//! - `base-codec` (Base32 / Base32Hex / Base58 / Base58Check / Base62 / Base85 / Bech32)
//! - `text-binary` (Binary / Decimal ASCII / Hexdump / Endianness swap)
//! - `classic-cipher` (ROT13 / ROT47 / Caesar / XOR / Morse / NATO phonetic)
//! - `punycode-qp` (IDNA Punycode / Quoted-Printable / MIME RFC 2047)
//! - `url-defang` (IOC Defang/Fang / Microsoft SafeLinks unwrap / UTM tracker strip)

mod base_codec;
mod classic_cipher;
mod punycode_qp;
mod text_binary;
mod url_defang;

pub use base_codec::BaseCodecTool;
pub use classic_cipher::ClassicCipherTool;
pub use punycode_qp::PunycodeQpTool;
pub use text_binary::TextBinaryTool;
pub use url_defang::UrlDefangTool;
