//! Document format parsers

mod doc;
mod docx;
#[cfg(feature = "epub")]
mod epub;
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
#[cfg(feature = "epub")]
pub use epub::EpubParser;
pub use msg::{MAX_MSG_LISTED_ITEMS, MsgParser};
pub use odp::OdpParser;
pub use ods::OdsParser;
pub use odt::OdtParser;
#[cfg(feature = "pdf")]
pub use pdf::PdfParser;
pub use ppt::PptParser;
pub use pptx::PptxParser;
pub use xls::{MAX_XLS_CELLS, XlsParser};
pub use xlsx::{MAX_XLSX_CELLS, XlsxParser};
