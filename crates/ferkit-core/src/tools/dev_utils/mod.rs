//! Everyday Developer Utilities:
//! - SQL Formatter (`sql-format`)
//! - XML / SVG Formatter & Validator (`xml-format`)
//! - Identifier Case Converter (`case-convert`)
//! - URL Slug Generator (`slugify`)
//! - Line Utilities: sort / unique / reverse / trim / strip empty / number (`line-tools`)
//! - Text Statistics & Shannon Entropy Analyzer (`text-stats`)
//! - Number Base / Radix Converter (`number-base`)
//! - CSS Color Converter: HEX <-> RGB <-> HSL + WCAG 2.1 (`color-convert`)
//! - Unix `chmod` Permission Calculator with setuid/setgid/sticky support (`chmod-calc`)

mod number_color_chmod;
mod sql_xml;
mod text_ops;

pub use number_color_chmod::{ChmodCalcTool, ColorConvertTool, NumberBaseTool};
pub use sql_xml::{SqlFormatTool, XmlFormatTool};
pub use text_ops::{CaseConvertTool, LineToolsTool, SlugifyTool, TextStatsTool};
