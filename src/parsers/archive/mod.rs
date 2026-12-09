//! Archive format parsers

mod tar;
mod zip;

pub use self::tar::TarParser;
pub use self::zip::ZipParser;
