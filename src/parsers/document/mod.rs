//! Document format parsers

mod compressed_rtf;
mod doc;
mod docx;
mod eml;
#[cfg(feature = "epub")]
mod epub;
mod mail;
mod msg;
mod odp;
mod ods;
mod odt;
mod ole;
#[cfg(feature = "pdf")]
mod pdf;
mod ppt;
mod pptx;
mod xls;
mod xlsx;

pub use doc::DocParser;
pub use docx::DocxParser;
pub use eml::EmlParser;
#[cfg(feature = "epub")]
pub use epub::EpubParser;
pub use mail::MAX_MSG_LISTED_ITEMS;
pub use msg::MsgParser;
pub use odp::OdpParser;
pub use ods::OdsParser;
pub use odt::OdtParser;
#[cfg(feature = "pdf")]
pub use pdf::PdfParser;
pub use ppt::PptParser;
pub use pptx::PptxParser;
pub use xls::{MAX_XLS_CELLS, XlsParser};
pub use xlsx::{MAX_XLSX_CELLS, XlsxParser};
