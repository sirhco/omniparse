//! Archive format parsers

mod gzip;
mod tar;
mod zip;

pub use self::gzip::{GzipParser, MAX_GZIP_INFLATE_RATIO, MAX_GZIP_INFLATED_BYTES};
pub use self::tar::TarParser;
pub use self::zip::ZipParser;
