//! Type detection implementation

use super::confidence::calculate_confidence;
use super::magic::{
    MagicPattern, detect_ole2_type, detect_ole2_type_with_fallback, detect_openxml_type,
    detect_zip_container_type, get_magic_patterns,
};
use crate::core::Result;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Detection method used to identify file type
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectionMethod {
    /// Detected via magic byte patterns
    MagicBytes,
    /// Detected via content analysis heuristics
    ContentAnalysis,
    /// Detected via file extension only
    Extension,
    /// Detection method unknown or failed
    Unknown,
}

/// Result of type detection operation
#[derive(Debug, Clone)]
pub struct DetectionResult {
    /// Detected MIME type
    pub mime_type: String,
    /// Confidence score (0.0 to 1.0)
    pub confidence: f32,
    /// Method used for detection
    pub detected_by: DetectionMethod,
}

/// Trait for type detectors
pub trait Detector {
    /// Detect file type from data and optional filename
    fn detect(&self, data: &[u8], filename: Option<&str>) -> DetectionResult;
}

/// Main type detector implementation
/// How many leading bytes `detect_from_path` reads for detection.
const DETECTION_SAMPLE_SIZE: usize = 8192;

/// Header fields that mark a header block as an email message's.
const EMAIL_HEADER_FIELDS: &[&str] = &[
    "from",
    "to",
    "cc",
    "subject",
    "date",
    "message-id",
    "received",
    "return-path",
    "mime-version",
    "reply-to",
    "sender",
    "delivered-to",
    "in-reply-to",
    "references",
    "content-type",
];

/// Whether `data` starts with an email message's header block (RFC 5322):
/// every line up to the first blank line is a `Name: value` field or a
/// folded continuation, there are at least three fields, and they include
/// `From` or `Received` plus two other common email fields.
///
/// A leading mbox envelope line (`From sender date`, no colon), as Unix
/// mail tools save, is skipped.
///
/// Only the header block is inspected, and it need not be UTF-8, so a
/// message with an 8-bit body is still recognised. When `truncated` is set
/// the data is a prefix of a larger file, so a header block that runs to
/// the end (minus a partial last line) is accepted.
fn looks_like_email(data: &[u8], truncated: bool) -> bool {
    let data = skip_mbox_envelope(data);
    let mut fields = 0usize;
    let mut known = std::collections::HashSet::new();
    let mut lines = data.split(|&b| b == b'\n').peekable();
    while let Some(line) = lines.next() {
        // The last piece is either empty (the data ended with a newline) or
        // an unterminated line, partial when the sample was truncated.
        if lines.peek().is_none() && (truncated || line.is_empty()) {
            break;
        }
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            return fields >= 3
                && (known.contains("from") || known.contains("received"))
                && known.len() >= 3;
        }
        if line[0] == b' ' || line[0] == b'\t' {
            if fields == 0 {
                return false;
            }
            continue;
        }
        let Some(colon) = line.iter().position(|&b| b == b':') else {
            return false;
        };
        let name = &line[..colon];
        // RFC 5322 field-name: printable ASCII except ':' (and no spaces).
        if name.is_empty() || name.len() > 76 || !name.iter().all(|&b| (33..=126).contains(&b)) {
            return false;
        }
        fields += 1;
        let name = String::from_utf8_lossy(name).to_ascii_lowercase();
        if EMAIL_HEADER_FIELDS.contains(&name.as_str()) {
            known.insert(name);
        }
    }
    // No blank line: only a truncated sample may end inside the headers.
    truncated
        && fields >= 3
        && (known.contains("from") || known.contains("received"))
        && known.len() >= 3
}

/// `data` without a leading mbox envelope line (`From sender date`).
pub(crate) fn skip_mbox_envelope(data: &[u8]) -> &[u8] {
    if data.starts_with(b"From ")
        && let Some(end) = data.iter().position(|&b| b == b'\n')
    {
        return &data[end + 1..];
    }
    data
}

/// Most rows inspected when deciding whether text is delimited data.
const DELIMITED_SAMPLE_ROWS: usize = 50;

/// Whether `text` reads as comma- or tab-separated data: at least two rows,
/// at least two fields per row, and the same field count on every row
/// (quote-aware, so `"Smith, J"` is one field). A comma in the first line
/// of prose is not enough.
///
/// When `truncated` is set the text is a prefix of a larger file, so its
/// last line may be a partial row and is ignored.
fn looks_like_delimited(text: &str, truncated: bool) -> bool {
    let mut sample = text;
    if truncated && let Some(cut) = sample.rfind('\n') {
        sample = &sample[..cut];
    }
    b",\t".iter().any(|&delimiter| {
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .flexible(false)
            .from_reader(sample.as_bytes());
        let mut rows = 0;
        for record in reader.records().take(DELIMITED_SAMPLE_ROWS) {
            match record {
                Ok(r) if r.len() >= 2 => rows += 1,
                _ => return false,
            }
        }
        rows >= 2
    })
}

pub struct TypeDetector {
    magic_patterns: Vec<MagicPattern>,
}

impl TypeDetector {
    /// Create a new TypeDetector with default magic patterns
    pub fn new() -> Self {
        Self {
            magic_patterns: get_magic_patterns(),
        }
    }

    /// Detect file type from bytes
    pub fn detect_from_bytes(&self, data: &[u8]) -> DetectionResult {
        // Check for OpenXML formats first (XLSX, PPTX, DOCX, etc.)
        // This needs to be done before generic ZIP detection
        if data.len() >= 4
            && &data[0..4] == b"PK\x03\x04"
            && let Some(mime_type) = detect_openxml_type(data)
        {
            return DetectionResult {
                mime_type,
                confidence: 0.95,
                detected_by: DetectionMethod::MagicBytes,
            };
        }

        // Check for OLE2 formats (DOC, XLS, PPT)
        // This needs to be done before generic OLE2 detection
        if data.len() >= 8
            && &data[0..8] == b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"
            && let Some((mime_type, confidence)) = detect_ole2_type(data)
        {
            return DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::MagicBytes,
            };
        }

        // Try magic bytes
        if let Some((mime_type, confidence)) = self.check_magic_bytes(data) {
            return DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::MagicBytes,
            };
        }

        // Try content analysis
        if let Some((mime_type, confidence)) = self.analyze_content(data) {
            return DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::ContentAnalysis,
            };
        }

        // Unknown type
        DetectionResult {
            mime_type: "application/octet-stream".to_string(),
            confidence: 0.1,
            detected_by: DetectionMethod::Unknown,
        }
    }

    /// Detect file type from a file path
    pub fn detect_from_path(&self, path: &Path) -> Result<DetectionResult> {
        // Read first 8KB for magic byte detection
        let mut file = File::open(path)?;
        let mut buffer = vec![0u8; DETECTION_SAMPLE_SIZE];
        let bytes_read = file.read(&mut buffer)?;
        buffer.truncate(bytes_read);

        // Check for OpenXML formats first (XLSX, PPTX, DOCX, etc.)
        // This needs to be done before generic ZIP detection
        if buffer.len() >= 4 && &buffer[0..4] == b"PK\x03\x04" {
            // The archive directory sits at the end of the file, beyond the
            // 8 KB sample for any container larger than that, so read it from
            // the file itself.
            if let Some(mime_type) = detect_zip_container_type(File::open(path)?) {
                return Ok(DetectionResult {
                    mime_type,
                    confidence: 0.95,
                    detected_by: DetectionMethod::MagicBytes,
                });
            }
        }

        // Check for OLE2 formats (DOC, XLS, PPT)
        // This needs to be done before generic OLE2 detection
        // The directory can sit anywhere in the file, so open the container
        // from the file itself; the 8 KB sample is only scanned for stream
        // names if the file cannot be opened as a container.
        if buffer.len() >= 512
            && &buffer[0..8] == b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"
            && let Some((mime_type, confidence)) =
                detect_ole2_type_with_fallback(File::open(path)?, &buffer)
        {
            return Ok(DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::MagicBytes,
            });
        }

        // Try magic bytes
        if let Some((mime_type, confidence)) = self.check_magic_bytes(&buffer) {
            if let Some(refined) = self.refine_generic_zip(&mime_type, path) {
                return Ok(refined);
            }
            return Ok(DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::MagicBytes,
            });
        }

        // Try content analysis
        if let Some((mime_type, confidence)) = self.analyze_content(&buffer) {
            if let Some(refined) = self.refine_plain_text(&mime_type, path) {
                return Ok(refined);
            }
            return Ok(DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::ContentAnalysis,
            });
        }

        // Try extension as fallback
        if let Some((mime_type, confidence)) = self.detect_from_extension(path) {
            return Ok(DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::Extension,
            });
        }

        // Unknown type
        Ok(DetectionResult {
            mime_type: "application/octet-stream".to_string(),
            confidence: 0.1,
            detected_by: DetectionMethod::Unknown,
        })
    }

    /// Check magic bytes against known patterns
    fn check_magic_bytes(&self, data: &[u8]) -> Option<(String, f32)> {
        for pattern in &self.magic_patterns {
            if pattern.matches(data) {
                let confidence = calculate_confidence(DetectionMethod::MagicBytes);
                return Some((pattern.mime_type.clone(), confidence));
            }
        }
        None
    }

    /// Analyze content using heuristics
    fn analyze_content(&self, data: &[u8]) -> Option<(String, f32)> {
        if data.is_empty() {
            return None;
        }

        // An email's header block; checked before the UTF-8 test, since the
        // body may be 8-bit text in another charset.
        if looks_like_email(data, data.len() >= DETECTION_SAMPLE_SIZE) {
            let confidence = calculate_confidence(DetectionMethod::ContentAnalysis);
            return Some(("message/rfc822".to_string(), confidence));
        }

        // Check if content is valid UTF-8 text
        if let Ok(text) = std::str::from_utf8(data) {
            // Check for JSON-like content
            let trimmed = text.trim();
            if (trimmed.starts_with('{') && trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && trimmed.ends_with(']'))
            {
                let confidence = calculate_confidence(DetectionMethod::ContentAnalysis);
                return Some(("application/json".to_string(), confidence));
            }

            // Check for XML-like content
            if trimmed.starts_with('<') && trimmed.contains('>') {
                let confidence = calculate_confidence(DetectionMethod::ContentAnalysis);
                if trimmed.contains("<?xml") {
                    return Some(("text/xml".to_string(), confidence));
                } else if trimmed.contains("<html") || trimmed.contains("<HTML") {
                    return Some(("text/html".to_string(), confidence));
                } else if trimmed.contains("<svg") {
                    return Some(("image/svg+xml".to_string(), confidence));
                }
                return Some(("text/xml".to_string(), confidence));
            }

            // Check for CSS-like content
            if self.looks_like_css(text) {
                // CSS detection has lower confidence (0.6) as specified in requirements
                return Some(("text/css".to_string(), 0.6));
            }

            // Check for CSV-like content
            if looks_like_delimited(text, data.len() >= DETECTION_SAMPLE_SIZE) {
                let confidence = calculate_confidence(DetectionMethod::ContentAnalysis);
                return Some(("text/csv".to_string(), confidence));
            }

            // Default to plain text
            let confidence = calculate_confidence(DetectionMethod::ContentAnalysis);
            return Some(("text/plain".to_string(), confidence));
        }

        None
    }

    /// Check if content looks like CSS
    fn looks_like_css(&self, text: &str) -> bool {
        let trimmed = text.trim();

        // Empty or very short content is unlikely to be CSS
        if trimmed.len() < 10 {
            return false;
        }

        // Count CSS-like patterns
        let mut css_indicators = 0;

        // Check for CSS selectors and rules (e.g., "selector { property: value; }")
        if trimmed.contains('{') && trimmed.contains('}') && trimmed.contains(':') {
            css_indicators += 1;
        }

        // Check for common CSS at-rules
        let at_rules = [
            "@import",
            "@media",
            "@charset",
            "@font-face",
            "@keyframes",
            "@supports",
        ];
        for at_rule in &at_rules {
            if trimmed.contains(at_rule) {
                css_indicators += 1;
                break;
            }
        }

        // Check for common CSS properties
        let common_properties = [
            "color:",
            "background:",
            "margin:",
            "padding:",
            "font-",
            "border:",
            "width:",
            "height:",
            "display:",
            "position:",
        ];
        for prop in &common_properties {
            if trimmed.contains(prop) {
                css_indicators += 1;
                break;
            }
        }

        // Check for semicolons (common in CSS)
        if trimmed.contains(';') {
            css_indicators += 1;
        }

        // Require at least 2 indicators to consider it CSS
        css_indicators >= 2
    }

    /// A ZIP that isn't recognisably OpenXML, OpenDocument or EPUB is
    /// labelled `application/zip`. If its name says it is one of those
    /// formats, trust the name, so the matching parser reports what is wrong
    /// with the file (corrupt, encrypted, ...) instead of the archive parser
    /// listing its entries.
    fn refine_generic_zip(&self, content_mime: &str, path: &Path) -> Option<DetectionResult> {
        const ZIP_DOCUMENT_TYPES: [&str; 7] = [
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "application/vnd.oasis.opendocument.text",
            "application/vnd.oasis.opendocument.spreadsheet",
            "application/vnd.oasis.opendocument.presentation",
            "application/epub+zip",
        ];
        if content_mime != "application/zip" {
            return None;
        }
        let (mime_type, confidence) = self.detect_from_extension(path)?;
        if !ZIP_DOCUMENT_TYPES.contains(&mime_type.as_str()) {
            return None;
        }
        Some(DetectionResult {
            mime_type,
            confidence,
            detected_by: DetectionMethod::Extension,
        })
    }

    /// Content analysis labels any UTF-8 text it can't classify as
    /// `text/plain`, which would stop the extension fallback from ever
    /// running. Let the extension refine that guess, but only to another
    /// `text/*` type (Markdown, CSV, CSS, ...): those parsers accept any text,
    /// whereas e.g. `.json` content that isn't JSON should stay plain text.
    fn refine_plain_text(&self, content_mime: &str, path: &Path) -> Option<DetectionResult> {
        if content_mime != "text/plain" {
            return None;
        }
        let (mime_type, confidence) = self.detect_from_extension(path)?;
        if !mime_type.starts_with("text/") || mime_type == "text/plain" {
            return None;
        }
        Some(DetectionResult {
            mime_type,
            confidence,
            detected_by: DetectionMethod::Extension,
        })
    }

    /// Detect from file extension as fallback
    pub(crate) fn detect_from_extension(&self, path: &Path) -> Option<(String, f32)> {
        let extension = path.extension()?.to_str()?.to_lowercase();

        let mime_type = match extension.as_str() {
            // Documents
            "pdf" => "application/pdf",
            "doc" => "application/msword",
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "odt" => "application/vnd.oasis.opendocument.text",
            "rtf" => "application/rtf",
            "msg" => "application/vnd.ms-outlook",
            "eml" => "message/rfc822",

            // Spreadsheets
            "xls" => "application/vnd.ms-excel",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "ods" => "application/vnd.oasis.opendocument.spreadsheet",

            // Presentations
            "ppt" => "application/vnd.ms-powerpoint",
            "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "odp" => "application/vnd.oasis.opendocument.presentation",

            // Images
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            "tiff" | "tif" => "image/tiff",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "ico" => "image/x-icon",

            // Archives
            "zip" => "application/zip",
            "tar" => "application/x-tar",
            "gz" | "tgz" => "application/gzip",
            "bz2" => "application/x-bzip2",
            "7z" => "application/x-7z-compressed",
            "rar" => "application/x-rar-compressed",
            "xz" => "application/x-xz",

            // Text
            "txt" => "text/plain",
            "csv" => "text/csv",
            "json" => "application/json",
            "xml" => "text/xml",
            "html" | "htm" => "text/html",
            "css" => "text/css",
            "md" | "markdown" => "text/markdown",
            "epub" => "application/epub+zip",

            // Audio
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "flac" => "audio/x-flac",
            "ogg" => "audio/ogg",
            "m4a" => "audio/x-m4a",

            // Video
            "mp4" => "video/mp4",
            "avi" => "video/x-msvideo",
            "mkv" => "video/x-matroska",
            "webm" => "video/webm",
            "mov" => "video/quicktime",

            _ => return None,
        };

        let confidence = calculate_confidence(DetectionMethod::Extension);
        Some((mime_type.to_string(), confidence))
    }
}

impl Default for TypeDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl Detector for TypeDetector {
    fn detect(&self, data: &[u8], filename: Option<&str>) -> DetectionResult {
        // Check for OpenXML formats first (XLSX, PPTX, DOCX, etc.)
        // This needs to be done before generic ZIP detection
        if data.len() >= 4
            && &data[0..4] == b"PK\x03\x04"
            && let Some(mime_type) = detect_openxml_type(data)
        {
            return DetectionResult {
                mime_type,
                confidence: 0.95,
                detected_by: DetectionMethod::MagicBytes,
            };
        }

        // Check for OLE2 formats (DOC, XLS, PPT)
        // This needs to be done before generic OLE2 detection
        if data.len() >= 8
            && &data[0..8] == b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"
            && let Some((mime_type, confidence)) = detect_ole2_type(data)
        {
            return DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::MagicBytes,
            };
        }

        // Try magic bytes
        if let Some((mime_type, confidence)) = self.check_magic_bytes(data) {
            if let Some(refined) =
                filename.and_then(|f| self.refine_generic_zip(&mime_type, Path::new(f)))
            {
                return refined;
            }
            return DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::MagicBytes,
            };
        }

        // Try content analysis
        if let Some((mime_type, confidence)) = self.analyze_content(data) {
            if let Some(refined) =
                filename.and_then(|f| self.refine_plain_text(&mime_type, Path::new(f)))
            {
                return refined;
            }
            return DetectionResult {
                mime_type,
                confidence,
                detected_by: DetectionMethod::ContentAnalysis,
            };
        }

        // Try extension if filename provided
        if let Some(filename) = filename {
            let path = Path::new(filename);
            if let Some((mime_type, confidence)) = self.detect_from_extension(path) {
                return DetectionResult {
                    mime_type,
                    confidence,
                    detected_by: DetectionMethod::Extension,
                };
            }
        }

        // Unknown type
        DetectionResult {
            mime_type: "application/octet-stream".to_string(),
            confidence: 0.1,
            detected_by: DetectionMethod::Unknown,
        }
    }
}
