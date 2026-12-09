//! Document format parsers

mod doc;
mod docx;
#[cfg(feature = "epub")]
mod epub;
mod odp;
mod ods;
mod odt;
#[allow(dead_code)]
// TEMPORARY: doc.rs and ppt.rs start using these helpers in Tasks 8-9; Task 9 removes this line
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
pub use odp::OdpParser;
pub use ods::OdsParser;
pub use odt::OdtParser;
#[cfg(feature = "pdf")]
pub use pdf::PdfParser;
pub use ppt::PptParser;
pub use pptx::PptxParser;
pub use xls::XlsParser;
pub use xlsx::XlsxParser;
