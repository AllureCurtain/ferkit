//! IDs, QR/barcode, media inspection & generators.

pub mod ascii_tree;
pub mod barcode_gen;
pub mod gitignore_gen;
pub mod id_gen;
pub mod id_inspect;
pub mod image_inspect;
pub mod lorem;
pub mod meta_tags;
pub mod password_gen;
pub mod qr;
pub mod qr_decode;
pub mod svg_placeholder;

pub use ascii_tree::AsciiTreeTool;
pub use barcode_gen::BarcodeGenTool;
pub use gitignore_gen::GitignoreGenTool;
pub use id_gen::IdGenTool;
pub use id_inspect::IdInspectTool;
pub use image_inspect::ImageInspectTool;
pub use lorem::LoremGenTool;
pub use meta_tags::MetaTagsTool;
pub use password_gen::PasswordGenTool;
pub use qr::QrGenerateTool;
pub use qr_decode::QrDecodeTool;
pub use svg_placeholder::SvgPlaceholderTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    registry.register(id_gen::IdGenTool);
    registry.register(id_inspect::IdInspectTool);
    registry.register(password_gen::PasswordGenTool);
    registry.register(qr::QrGenerateTool);
    registry.register(qr_decode::QrDecodeTool);
    registry.register(barcode_gen::BarcodeGenTool);
    registry.register(svg_placeholder::SvgPlaceholderTool);
    registry.register(image_inspect::ImageInspectTool);
    registry.register(ascii_tree::AsciiTreeTool);
    registry.register(gitignore_gen::GitignoreGenTool);
    registry.register(meta_tags::MetaTagsTool);
    registry.register(lorem::LoremGenTool);
}
