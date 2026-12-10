//! Gzip (`.gz`, `.tgz`, `.tar.gz`): decompress, then hand the contents to the
//! parser for their own type, so a `.tar.gz` lists its files and a `.json.gz`
//! extracts its JSON.

use std::io::{self, Read};
use std::path::Path;

use flate2::read::MultiGzDecoder;

use crate::core::{Error, ExtractionResult, MetadataValue, Result};
use crate::detection::TypeDetector;
use crate::parsers::{Parser, default_registry};

/// Bytes a gzip file may decompress to, unless the file is large enough that
/// [`MAX_GZIP_INFLATE_RATIO`] allows more.
pub const MAX_GZIP_INFLATED_BYTES: u64 = 256 * 1024 * 1024;

/// A gzip file may also decompress to this many times its own size. Text and
/// tarballs compress about 3–20:1; a decompression bomb is around 1000:1.
pub const MAX_GZIP_INFLATE_RATIO: u64 = 50;

const GZIP_TYPES: [&str; 2] = ["application/gzip", "application/x-gzip"];

/// Parser for gzip-compressed files
pub struct GzipParser;

impl Parser for GzipParser {
    fn supported_types(&self) -> &[&str] {
        &GZIP_TYPES
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        let limit =
            MAX_GZIP_INFLATED_BYTES.max(MAX_GZIP_INFLATE_RATIO.saturating_mul(data.len() as u64));
        // Count first, keeping nothing, so a bomb is refused before allocating.
        let size = inflated_size(data, limit)?;
        if size > limit {
            return Err(Error::ParseError(format!(
                "gzip data inflates to more than {limit} bytes from a {} byte file, \
                 over the inflate limit",
                data.len()
            )));
        }

        let mut decoder = MultiGzDecoder::new(data);
        let mut inner = Vec::with_capacity(size as usize);
        decoder
            .read_to_end(&mut inner)
            .map_err(|e| Error::CorruptedFile(format!("Invalid gzip data: {e}")))?;
        let original_filename = decoder
            .header()
            .and_then(|h| h.filename())
            .map(|name| String::from_utf8_lossy(name).into_owned());

        let inner_type = inner_mime_type(&inner, original_filename.as_deref());
        if GZIP_TYPES.contains(&inner_type.as_str()) {
            return Err(Error::UnsupportedFormat(
                "gzip inside gzip is not unpacked".to_string(),
            ));
        }
        let parser = default_registry()
            .get_parser(&inner_type)
            .ok_or_else(|| Error::UnsupportedFormat(format!("{inner_type} inside gzip")))?;

        let mut result = parser.parse(&inner, &inner_type)?;
        result.mime_type = mime_type.to_string();
        let metadata = &mut result.metadata;
        metadata.insert(
            "compression".to_string(),
            MetadataValue::Text("gzip".to_string()),
        );
        metadata.insert(
            "inner_mime_type".to_string(),
            MetadataValue::Text(inner_type),
        );
        metadata.insert(
            "compressed_size".to_string(),
            MetadataValue::Number(data.len() as i64),
        );
        metadata.insert(
            "uncompressed_size".to_string(),
            MetadataValue::Number(inner.len() as i64),
        );
        if let Some(name) = original_filename {
            metadata.insert("original_filename".to_string(), MetadataValue::Text(name));
        }
        Ok(result)
    }

    fn name(&self) -> &str {
        "GzipParser"
    }
}

/// How many bytes `data` decompresses to, counting at most `limit + 1`.
fn inflated_size(data: &[u8], limit: u64) -> Result<u64> {
    let mut counting = MultiGzDecoder::new(data).take(limit.saturating_add(1));
    io::copy(&mut counting, &mut io::sink())
        .map_err(|e| Error::CorruptedFile(format!("Invalid gzip data: {e}")))
}

/// The type of the decompressed bytes. Content wins, except that a generic
/// answer (plain text, unknown binary) defers to the original file name's
/// extension when a parser exists for it, so `data.csv.gz` parses as CSV.
fn inner_mime_type(inner: &[u8], original_filename: Option<&str>) -> String {
    let detector = TypeDetector::new();
    let detected = detector.detect_from_bytes(inner).mime_type;
    let generic = matches!(detected.as_str(), "text/plain" | "application/octet-stream");
    if generic
        && let Some(name) = original_filename
        && let Some((by_name, _)) = detector.detect_from_extension(Path::new(name))
        && default_registry().get_parser(&by_name).is_some()
    {
        return by_name;
    }
    detected
}
