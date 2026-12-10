//! JPEG image parser

use crate::core::{ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::parsers::image::exif::extract_exif_fields;
use crate::parsers::image::maybe_ocr_content;

/// Parser for JPEG images
pub struct JpegParser;

impl Parser for JpegParser {
    fn supported_types(&self) -> &[&str] {
        &["image/jpeg", "image/jpg"]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        let img = super::read_header(data, "JPEG")?;

        let mut metadata = Metadata::new();
        metadata.insert("width".to_string(), MetadataValue::Number(img.width as i64));
        metadata.insert(
            "height".to_string(),
            MetadataValue::Number(img.height as i64),
        );
        metadata.insert(
            "color_type".to_string(),
            MetadataValue::Text(format!("{:?}", img.color)),
        );

        for (key, value) in extract_exif_fields(data) {
            metadata.insert(key, value);
        }

        let content = maybe_ocr_content(data, &mut metadata);

        Ok(ExtractionResult {
            mime_type: mime_type.to_string(),
            content,
            metadata,
            detection_confidence: 0.0,
        })
    }

    fn name(&self) -> &str {
        "JpegParser"
    }
}
