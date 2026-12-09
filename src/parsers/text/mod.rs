//! Text format parsers

mod css;
mod csv;
mod html;
mod json;
#[cfg(feature = "markdown")]
mod markdown;
mod plain;
mod rtf;
mod xml;

pub use css::CssParser;
pub use csv::CsvParser;
pub use html::HtmlParser;
pub use json::JsonParser;
#[cfg(feature = "markdown")]
pub use markdown::MarkdownParser;
pub use plain::PlainTextParser;
pub use rtf::RtfParser;
pub use xml::XmlParser;
