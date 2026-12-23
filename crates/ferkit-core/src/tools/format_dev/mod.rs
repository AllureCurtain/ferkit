//! SQL, XML, Markdown, code formatting & developer reference tools.

pub mod cheatsheet;
pub mod code_format;
mod developer;
pub mod docker_compose;
pub mod env_diff;
pub mod html_to_markdown;
pub use super::markdown;
pub mod math_bitwise;
pub mod number_color_chmod;
pub mod semver_tool;
pub mod sql_bind;
pub mod sql_transpile;
pub mod sql_xml;
pub mod svg_jsx;
pub mod text_template;
pub mod xml_query;

pub use cheatsheet::CheatsheetTool;
pub use code_format::CodeFormatTool;
pub use docker_compose::DockerComposeTool;
pub use env_diff::EnvDiffTool;
pub use html_to_markdown::HtmlToMarkdownTool;
pub use markdown::MarkdownHtmlTool;
pub use math_bitwise::MathBitwiseTool;
pub use number_color_chmod::ChmodCalcTool;
pub use number_color_chmod::ColorConvertTool;
pub use number_color_chmod::NumberBaseTool;
pub use semver_tool::SemverTool;
pub use sql_bind::SqlBindTool;
pub use sql_transpile::SqlTranspileTool;
pub use sql_xml::SqlFormatTool;
pub use sql_xml::XmlFormatTool;
pub use svg_jsx::SvgJsxTool;
pub use text_template::TextTemplateTool;
pub use xml_query::XmlQueryTool;

use crate::registry::ToolRegistry;

/// Registers this category's tools into `registry`.
pub fn register(registry: &mut ToolRegistry) {
    developer::register(registry);
    registry.register(sql_xml::SqlFormatTool);
    registry.register(sql_bind::SqlBindTool);
    registry.register(sql_xml::XmlFormatTool);
    registry.register(markdown::MarkdownHtmlTool);
    registry.register(html_to_markdown::HtmlToMarkdownTool);
    registry.register(svg_jsx::SvgJsxTool);
    registry.register(code_format::CodeFormatTool);
    registry.register(semver_tool::SemverTool);
    registry.register(env_diff::EnvDiffTool);
    registry.register(docker_compose::DockerComposeTool);
    registry.register(number_color_chmod::ColorConvertTool);
    registry.register(number_color_chmod::NumberBaseTool);
    registry.register(number_color_chmod::ChmodCalcTool);
    registry.register(math_bitwise::MathBitwiseTool);
    registry.register(cheatsheet::CheatsheetTool);
    registry.register(xml_query::XmlQueryTool);
    registry.register(text_template::TextTemplateTool);
    registry.register(sql_transpile::SqlTranspileTool);
}
