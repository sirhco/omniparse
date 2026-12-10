//! Image format parsers

mod exif;
mod jpeg;
mod png;
#[cfg(feature = "svg")]
mod svg;
mod tiff;
#[cfg(feature = "webp")]
mod webp;

pub use jpeg::JpegParser;
pub use png::PngParser;
#[cfg(feature = "svg")]
pub use svg::SvgParser;
pub use tiff::TiffParser;
#[cfg(feature = "webp")]
pub use webp::WebpParser;

#[cfg(feature = "ocr")]
use crate::core::MetadataValue;
use crate::core::{Content, Error, Metadata, Result};
use image::{ColorType, ImageDecoder, ImageReader};
use std::io::Cursor;

/// What the image parsers report about the pixels, read from the header.
pub(crate) struct ImageHeader {
    pub width: u32,
    pub height: u32,
    pub color: ColorType,
}

/// Width, height and colour type from an image's header, without decoding
/// its pixels: a few KB can claim a huge image (the `image` fuzz target found
/// a 3.6 KB JPEG that decodes to ~476 MB). OCR decodes separately when on.
/// `format` names the format in error messages.
pub(crate) fn read_header(data: &[u8], format: &str) -> Result<ImageHeader> {
    let decoder = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| Error::ParseError(format!("Failed to read {format}: {e}")))?
        .into_decoder()
        .map_err(|e| Error::ParseError(format!("Failed to decode {format}: {e}")))?;
    let (width, height) = decoder.dimensions();
    Ok(ImageHeader {
        width,
        height,
        color: decoder.color_type(),
    })
}

/// Run OCR on raw image bytes when the `ocr` feature is enabled and the
/// `OMNIPARSE_OCR=classical|ml` runtime gate is set. Populates structured metadata:
///
/// - `ocr_status`: one of `disabled`, `no_text_found`, `error`, `recognized`.
/// - `ocr_applied`: `true` only when text was recognized.
/// - `ocr_confidence`: mean confidence (only for `recognized` and
///   `no_text_found`).
/// - `ocr_regions`: number of candidate regions examined (only for
///   `no_text_found`).
/// - `ocr_error`: human-readable error string (only for `error`).
///
/// Returns `Content::Text(text)` on successful recognition, else
/// `Content::None`. Callers always get the same return shape regardless of
/// whether the `ocr` feature is compiled in.
pub(crate) fn maybe_ocr_content(_data: &[u8], _metadata: &mut Metadata) -> Content {
    #[cfg(feature = "ocr")]
    {
        use crate::ocr::{OcrAttempt, run_ocr};
        match run_ocr(_data) {
            OcrAttempt::Disabled => {
                // Leave metadata untouched so no-OCR behavior matches the
                // feature-disabled build exactly.
            }
            OcrAttempt::NoTextFound {
                mean_confidence,
                regions,
            } => {
                _metadata.insert(
                    "ocr_status".to_string(),
                    MetadataValue::Text("no_text_found".into()),
                );
                _metadata.insert("ocr_applied".to_string(), MetadataValue::Boolean(false));
                _metadata.insert(
                    "ocr_confidence".to_string(),
                    MetadataValue::Float(mean_confidence as f64),
                );
                _metadata.insert(
                    "ocr_regions".to_string(),
                    MetadataValue::Number(regions as i64),
                );
            }
            OcrAttempt::Error(msg) => {
                _metadata.insert(
                    "ocr_status".to_string(),
                    MetadataValue::Text("error".into()),
                );
                _metadata.insert("ocr_applied".to_string(), MetadataValue::Boolean(false));
                _metadata.insert("ocr_error".to_string(), MetadataValue::Text(msg));
            }
            OcrAttempt::Recognized {
                text,
                mean_confidence,
            } => {
                _metadata.insert(
                    "ocr_status".to_string(),
                    MetadataValue::Text("recognized".into()),
                );
                _metadata.insert("ocr_applied".to_string(), MetadataValue::Boolean(true));
                _metadata.insert(
                    "ocr_confidence".to_string(),
                    MetadataValue::Float(mean_confidence as f64),
                );
                return Content::Text(text);
            }
        }
    }
    Content::None
}
