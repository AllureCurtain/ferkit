//! Media, Barcode, SVG, QR Decoding & Image Inspection tools:
//! - `barcode-gen` (Code 128B & EAN-13 barcode generator: SVG, Data URI, or Unicode blocks)
//! - `svg-placeholder` (Custom SVG placeholder image & Data URI generator)
//! - `qr-decode` (QR code image decoder from file path, raw bytes, or Base64 / Data URI)
//! - `image-inspect` (Image metadata inspector, lossless EXIF stripper, format converter & resizer)

mod barcode_gen;
mod image_inspect;
mod qr_decode;
mod svg_placeholder;

pub use barcode_gen::BarcodeGenTool;
pub use image_inspect::ImageInspectTool;
pub use qr_decode::QrDecodeTool;
pub use svg_placeholder::SvgPlaceholderTool;
