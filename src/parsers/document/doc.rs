//! DOC (Legacy Microsoft Word) parser implementation
//!
//! This parser provides basic support for legacy Microsoft Word .doc files (OLE2 format).
//! Note: Full DOC parsing is complex due to the proprietary binary format. This implementation
//! provides basic text extraction and metadata where possible.

use super::ole;
use crate::core::{Content, Error, ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::utils::security::{FileSizeLimits, validate_file_size};

/// Parser for Microsoft Word DOC files (legacy OLE2 format)
///
/// This parser provides basic support for extracting text and metadata from
/// legacy .doc files. Due to the complexity of the OLE2/Word binary format,
/// extraction capabilities may be limited compared to modern formats.
pub struct DocParser;

impl Parser for DocParser {
    fn name(&self) -> &str {
        "DocParser"
    }

    fn supported_types(&self) -> &[&str] {
        &["application/msword", "application/doc"]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        // Validate file size
        validate_file_size(data, FileSizeLimits::DOC, "DOC")?;

        // Validate OLE2 header
        if !is_ole2_file(data) {
            return Err(Error::ParseError(
                "Invalid DOC file: missing OLE2 header".to_string(),
            ));
        }

        let (content_text, metadata) = match parse_structured(data) {
            Ok((text, properties)) => {
                let mut metadata = Metadata::new();
                for (key, value) in properties {
                    metadata.insert(key, value);
                }
                metadata.insert(
                    "legacy_parse_strategy".to_string(),
                    MetadataValue::Text("structured".to_string()),
                );
                (text, metadata)
            }
            Err(Structured::Encrypted) => {
                return Err(Error::ParseError(
                    "File is password-protected or encrypted".to_string(),
                ));
            }
            Err(Structured::Fallback(_reason)) => {
                let text = extract_text(data)?;
                let mut metadata = extract_metadata(data)?;
                metadata.insert(
                    "legacy_parse_strategy".to_string(),
                    MetadataValue::Text("byte_scan".to_string()),
                );
                (text, metadata)
            }
        };

        Ok(ExtractionResult {
            mime_type: mime_type.to_string(),
            content: Content::Text(content_text),
            metadata,
            detection_confidence: 0.90,
        })
    }
}

/// Check if the data starts with OLE2 magic bytes
fn is_ole2_file(data: &[u8]) -> bool {
    data.len() >= 8 && data[0..8] == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]
}

/// Why the structured parse did not produce text.
enum Structured {
    /// The FIB says the document is encrypted: report it, don't fall back.
    Encrypted,
    /// Anything else: fall back to the byte scan.
    Fallback(String),
}

fn fallback(reason: &str) -> Structured {
    Structured::Fallback(reason.to_string())
}

/// The parts of the File Information Block the text extraction needs.
struct Fib {
    table_stream: &'static str,
    fc_clx: usize,
    lcb_clx: usize,
}

/// Parse the FIB at the start of the WordDocument stream (MS-DOC 2.5.1).
fn parse_fib(word: &[u8]) -> std::result::Result<Fib, Structured> {
    let short = || fallback("FIB truncated");
    if ole::read_u16(word, 0).ok_or_else(short)? != 0xA5EC {
        return Err(fallback("not a Word FIB"));
    }
    let n_fib = ole::read_u16(word, 2).ok_or_else(short)?;
    let flags = ole::read_u16(word, 0x0A).ok_or_else(short)?;
    if flags & 0x0100 != 0 {
        return Err(Structured::Encrypted);
    }
    if n_fib < 0x00C1 {
        return Err(fallback("pre-Word-97 FIB"));
    }
    let table_stream = if flags & 0x0200 != 0 {
        "1Table"
    } else {
        "0Table"
    };

    // FibBase (32 bytes), then csw + fibRgW, cslw + fibRgLw, cbRgFcLcb + pairs.
    let mut pos = 32;
    let csw = usize::from(ole::read_u16(word, pos).ok_or_else(short)?);
    pos += 2 + csw * 2;
    let cslw = usize::from(ole::read_u16(word, pos).ok_or_else(short)?);
    pos += 2 + cslw * 4;
    let cb_rg_fc_lcb = ole::read_u16(word, pos).ok_or_else(short)?;
    pos += 2;
    if cb_rg_fc_lcb < 0x5D {
        return Err(fallback("FibRgFcLcb97 missing"));
    }
    let fc_clx = ole::read_u32(word, pos + 33 * 8).ok_or_else(short)? as usize;
    let lcb_clx = ole::read_u32(word, pos + 33 * 8 + 4).ok_or_else(short)? as usize;
    if lcb_clx == 0 {
        return Err(fallback("empty CLX"));
    }
    Ok(Fib {
        table_stream,
        fc_clx,
        lcb_clx,
    })
}

/// Reassemble the document text from the CLX piece table (MS-DOC 2.9.38).
fn decode_pieces(word: &[u8], clx: &[u8]) -> std::result::Result<String, Structured> {
    let bad = || fallback("malformed piece table");
    let mut i = 0;
    // Skip Prc entries (property modifiers): 0x01, cbGrpprl u16, grpprl.
    while clx.get(i) == Some(&0x01) {
        let cb = usize::from(ole::read_u16(clx, i + 1).ok_or_else(bad)?);
        i += 3 + cb;
    }
    if clx.get(i) != Some(&0x02) {
        return Err(fallback("no Pcdt in CLX"));
    }
    let lcb = ole::read_u32(clx, i + 1).ok_or_else(bad)? as usize;
    let plc = clx
        .get(i + 5..(i + 5).checked_add(lcb).ok_or_else(bad)?)
        .ok_or_else(bad)?;
    if lcb < 4 || !(lcb - 4).is_multiple_of(12) {
        return Err(bad());
    }
    let n = (lcb - 4) / 12;
    let mut text = String::new();
    // Real documents' pieces don't overlap, so the source bytes they claim
    // can't exceed the stream. Bounding this stops overlapping pieces from
    // amplifying a small file into a huge string.
    let mut consumed: usize = 0;
    let mut claim = |bytes: usize| {
        consumed = consumed.checked_add(bytes).ok_or_else(bad)?;
        if consumed > word.len() {
            return Err(fallback("piece table larger than WordDocument stream"));
        }
        Ok(())
    };
    for k in 0..n {
        let cp_start = ole::read_u32(plc, k * 4).ok_or_else(bad)?;
        let cp_end = ole::read_u32(plc, (k + 1) * 4).ok_or_else(bad)?;
        let len = cp_end.checked_sub(cp_start).ok_or_else(bad)? as usize;
        let fc_raw = ole::read_u32(plc, (n + 1) * 4 + k * 8 + 2).ok_or_else(bad)?;
        let fc = (fc_raw & 0x3FFF_FFFF) as usize;
        if fc_raw & 0x4000_0000 != 0 {
            // Compressed: 8-bit cp1252 at fc / 2.
            let start = fc / 2;
            claim(len)?;
            let bytes = word
                .get(start..start.checked_add(len).ok_or_else(bad)?)
                .ok_or_else(bad)?;
            text.push_str(&ole::decode_cp1252(bytes));
        } else {
            let byte_len = len.checked_mul(2).ok_or_else(bad)?;
            claim(byte_len)?;
            let end = fc.checked_add(byte_len).ok_or_else(bad)?;
            text.push_str(&ole::decode_utf16le(word.get(fc..end).ok_or_else(bad)?));
        }
    }
    Ok(text)
}

/// Turn Word's in-band control characters into plain text: paragraph and
/// line marks become `\n`, cell marks `\t` and a row-end mark (the 0x07
/// directly after a cell mark) `\n`; a non-breaking hyphen (0x1E) becomes
/// `-`; field codes are dropped and field results kept; other C0 controls,
/// including the optional hyphen (0x1F), are removed.
fn clean_word_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    // One entry per open field: true while in its code (hidden), false once
    // its separator (0x14) has been seen and its result is showing.
    let mut fields: Vec<bool> = Vec::new();
    // How many entries of `fields` are `true`: text is hidden while any open
    // field is still in its code. A counter keeps this O(1) per character.
    let mut hidden: usize = 0;
    // True right after a cell mark (0x07): a second 0x07 is the row-end mark.
    let mut after_cell_mark = false;
    for c in raw.chars() {
        match c {
            '\u{13}' => {
                fields.push(true);
                hidden += 1;
                continue;
            }
            '\u{14}' => {
                if let Some(in_code) = fields.last_mut()
                    && *in_code
                {
                    *in_code = false;
                    hidden -= 1;
                }
                continue;
            }
            '\u{15}' => {
                if fields.pop() == Some(true) {
                    hidden -= 1;
                }
                continue;
            }
            _ => {}
        }
        if hidden > 0 {
            continue;
        }
        if c == '\u{07}' {
            if after_cell_mark {
                // Second 0x07 in a row: the row-end mark. End the line in
                // place of the tab the preceding cell mark emitted.
                if out.ends_with('\t') {
                    out.pop();
                }
                out.push('\n');
                after_cell_mark = false;
            } else {
                out.push('\t');
                after_cell_mark = true;
            }
            continue;
        }
        after_cell_mark = false;
        match c {
            '\r' | '\u{0B}' | '\u{0C}' => out.push('\n'),
            '\u{1E}' => out.push('-'),
            '\n' | '\t' => out.push(c),
            c if c < '\u{20}' => {}
            c => out.push(c),
        }
    }
    out.trim_end().to_string()
}

/// Text and SummaryInformation properties via the real Word structures.
fn parse_structured(
    data: &[u8],
) -> std::result::Result<(String, Vec<(String, MetadataValue)>), Structured> {
    let mut cf = ole::open(data).map_err(|e| Structured::Fallback(e.to_string()))?;
    let word = ole::read_stream(&mut cf, "WordDocument")
        .ok_or_else(|| fallback("missing WordDocument stream"))?;
    let fib = parse_fib(&word)?;
    let table = ole::read_stream(&mut cf, fib.table_stream)
        .ok_or_else(|| fallback("missing table stream"))?;
    let clx = fib
        .fc_clx
        .checked_add(fib.lcb_clx)
        .and_then(|end| table.get(fib.fc_clx..end))
        .ok_or_else(|| fallback("CLX outside table stream"))?;
    let text = clean_word_text(&decode_pieces(&word, clx)?);
    if text.trim().is_empty() {
        return Err(fallback("no text in piece table"));
    }
    Ok((text, ole::summary_info(&mut cf)))
}

/// Extract text content from DOC file
///
/// This is a basic implementation that attempts to extract readable text
/// from the OLE2 structure. Full DOC parsing would require a complete
/// implementation of the Word Binary File Format specification.
fn extract_text(data: &[u8]) -> Result<String> {
    // For now, we'll implement a basic text extraction strategy
    // A full implementation would parse the OLE2 structure and extract
    // the WordDocument stream, then parse the FIB (File Information Block)
    // and piece table to reconstruct the text.

    // Basic approach: scan for readable text sequences
    let text = extract_readable_text(data);

    if text.trim().is_empty() {
        return Err(Error::ParseError(
            "Unable to extract text from DOC file. Full DOC parsing requires complex OLE2 structure analysis.".to_string(),
        ));
    }

    Ok(text)
}

/// Extract readable ASCII/UTF-8 text from binary data
///
/// This is a fallback method that scans for readable text sequences.
/// It's not perfect but can extract some content from DOC files.
fn extract_readable_text(data: &[u8]) -> String {
    let mut text = String::new();
    let mut current_word = Vec::new();

    for &byte in data {
        // Check if byte is printable ASCII or common whitespace
        if (32..=126).contains(&byte) || byte == b'\n' || byte == b'\r' || byte == b'\t' {
            current_word.push(byte);
        } else if byte == 0 && !current_word.is_empty() {
            // Null byte might indicate end of text sequence
            if current_word.len() >= 3 {
                // Only keep sequences of 3+ characters
                if let Ok(s) = String::from_utf8(current_word.clone()) {
                    // Filter out sequences that look like binary data
                    if is_likely_text(&s) {
                        text.push_str(&s);
                        text.push(' ');
                    }
                }
            }
            current_word.clear();
        } else if !current_word.is_empty() {
            // Non-text byte encountered
            if current_word.len() >= 3
                && let Ok(s) = String::from_utf8(current_word.clone())
                && is_likely_text(&s)
            {
                text.push_str(&s);
                text.push(' ');
            }
            current_word.clear();
        }
    }

    // Handle any remaining text
    if current_word.len() >= 3
        && let Ok(s) = String::from_utf8(current_word)
        && is_likely_text(&s)
    {
        text.push_str(&s);
    }

    // Clean up the text
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Check if a string is likely to be actual text content
fn is_likely_text(s: &str) -> bool {
    if s.len() < 3 {
        return false;
    }

    // Count alphabetic characters
    let alpha_count = s.chars().filter(|c| c.is_alphabetic()).count();
    let total_chars = s.chars().count();

    // At least 50% should be alphabetic for it to be considered text
    alpha_count as f32 / total_chars as f32 >= 0.5
}

/// Extract metadata from DOC file
///
/// Attempts to extract basic metadata from the OLE2 structure.
/// This includes document properties if available.
fn extract_metadata(data: &[u8]) -> Result<Metadata> {
    let mut metadata = Metadata::new();

    // Add a note about limited support
    metadata.insert(
        "parser_note".to_string(),
        MetadataValue::Text(
            "Basic DOC support - full parsing requires OLE2 structure analysis".to_string(),
        ),
    );

    // Try to extract basic properties from OLE2 structure
    if let Ok(ole_metadata) = extract_ole2_metadata(data) {
        // Merge OLE2 metadata into our metadata
        for (key, value) in ole_metadata {
            metadata.insert(key, value);
        }
    }

    Ok(metadata)
}

/// Extract metadata from OLE2 SummaryInformation stream
///
/// This attempts to parse the OLE2 directory structure and extract
/// properties from the SummaryInformation stream if present.
fn extract_ole2_metadata(data: &[u8]) -> Result<Vec<(String, MetadataValue)>> {
    let mut metadata = Vec::new();

    // Basic OLE2 structure parsing
    // The OLE2 format is complex, so this is a simplified approach
    // that looks for common property patterns

    // Look for common metadata strings in the binary data
    // This is a heuristic approach that works for many DOC files

    // Try to find title (often appears near the beginning after certain markers)
    if let Some(title) = extract_property_string(data, b"Title")
        && !title.is_empty()
        && title.len() < 200
    {
        metadata.push(("title".to_string(), MetadataValue::Text(title)));
    }

    // Try to find author
    if let Some(author) = extract_property_string(data, b"Author")
        && !author.is_empty()
        && author.len() < 200
    {
        metadata.push(("author".to_string(), MetadataValue::Text(author)));
    }

    // Try to find subject
    if let Some(subject) = extract_property_string(data, b"Subject")
        && !subject.is_empty()
        && subject.len() < 200
    {
        metadata.push(("subject".to_string(), MetadataValue::Text(subject)));
    }

    Ok(metadata)
}

/// Extract a property string from OLE2 data
///
/// This is a heuristic approach that searches for property names
/// and extracts the following string data.
fn extract_property_string(data: &[u8], property_name: &[u8]) -> Option<String> {
    // Search for the property name in the data
    for i in 0..data.len().saturating_sub(property_name.len() + 100) {
        if data[i..i + property_name.len()] == *property_name {
            // Found the property name, try to extract the value
            // Skip ahead past the property name and some bytes
            let start = i + property_name.len();

            // Look for a string in the next 100 bytes
            for offset in 0..100 {
                let pos = start + offset;
                if pos >= data.len() {
                    break;
                }

                // Try to extract a null-terminated string
                if let Some(value) = extract_null_terminated_string(&data[pos..], 100)
                    && value.len() >= 2
                    && is_likely_text(&value)
                {
                    return Some(value);
                }
            }
        }
    }

    None
}

/// Extract a null-terminated string from binary data
fn extract_null_terminated_string(data: &[u8], max_len: usize) -> Option<String> {
    let mut bytes = Vec::new();

    for &byte in data.iter().take(max_len) {
        if byte == 0 {
            break;
        }
        if (32..=126).contains(&byte) {
            bytes.push(byte);
        } else if !bytes.is_empty() {
            // Non-printable character after we've started collecting
            break;
        }
    }

    if bytes.len() >= 2 {
        String::from_utf8(bytes).ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supported_types() {
        let parser = DocParser;
        let types = parser.supported_types();
        assert!(types.contains(&"application/msword"));
        assert!(types.contains(&"application/doc"));
    }

    #[test]
    fn test_parser_name() {
        let parser = DocParser;
        assert_eq!(parser.name(), "DocParser");
    }

    #[test]
    fn test_ole2_detection() {
        let ole2_header = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        assert!(is_ole2_file(&ole2_header));

        let invalid_header = vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        assert!(!is_ole2_file(&invalid_header));
    }

    #[test]
    fn test_is_likely_text() {
        assert!(is_likely_text("Hello World"));
        assert!(is_likely_text("Document"));
        assert!(!is_likely_text("123"));
        assert!(!is_likely_text("!!!"));
        assert!(!is_likely_text("ab")); // Too short
    }

    use crate::parsers::document::ole::test_support::build_container;

    const FLAG_ENCRYPTED: u16 = 0x0100;
    const FLAG_TABLE_1: u16 = 0x0200;
    const NFIB_WORD97: u16 = 0x00C1;

    /// A WordDocument stream with a Word 97 FIB whose CLX sits at offset 0
    /// of the table stream, plus text bytes placed at the given offsets.
    fn word_stream(
        flags: u16,
        n_fib: u16,
        lcb_clx: u32,
        placements: &[(usize, Vec<u8>)],
    ) -> Vec<u8> {
        let end = placements
            .iter()
            .map(|(at, b)| at + b.len())
            .max()
            .unwrap_or(0)
            .max(1024);
        let mut w = vec![0u8; end];
        w[0..2].copy_from_slice(&0xA5ECu16.to_le_bytes());
        w[2..4].copy_from_slice(&n_fib.to_le_bytes());
        w[0x0A..0x0C].copy_from_slice(&flags.to_le_bytes());
        let mut pos = 32;
        w[pos..pos + 2].copy_from_slice(&14u16.to_le_bytes()); // csw
        pos += 2 + 14 * 2;
        w[pos..pos + 2].copy_from_slice(&22u16.to_le_bytes()); // cslw
        pos += 2 + 22 * 4;
        w[pos..pos + 2].copy_from_slice(&0x5Du16.to_le_bytes()); // cbRgFcLcb
        pos += 2;
        let clx_entry = pos + 33 * 8; // fcClx / lcbClx
        w[clx_entry..clx_entry + 4].copy_from_slice(&0u32.to_le_bytes());
        w[clx_entry + 4..clx_entry + 8].copy_from_slice(&lcb_clx.to_le_bytes());
        for (at, bytes) in placements {
            w[*at..at + bytes.len()].copy_from_slice(bytes);
        }
        w
    }

    /// A CLX holding only a piece table: (character count, raw FcCompressed).
    fn clx(pieces: &[(u32, u32)]) -> Vec<u8> {
        let mut plc = Vec::new();
        let mut cp = 0u32;
        plc.extend(cp.to_le_bytes());
        for (len, _) in pieces {
            cp += len;
            plc.extend(cp.to_le_bytes());
        }
        for (_, fc) in pieces {
            plc.extend(0u16.to_le_bytes());
            plc.extend(fc.to_le_bytes());
            plc.extend(0u16.to_le_bytes());
        }
        let mut out = vec![0x02];
        out.extend((plc.len() as u32).to_le_bytes());
        out.extend(plc);
        out
    }

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn meta_text(r: &ExtractionResult, key: &str) -> Option<String> {
        match r.metadata.get(key) {
            Some(MetadataValue::Text(s)) => Some(s.clone()),
            _ => None,
        }
    }

    fn text_of(r: &ExtractionResult) -> &str {
        match &r.content {
            Content::Text(t) => t,
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn structured_parse_decodes_compressed_and_utf16_pieces() {
        let cp1252 = b"Hello \x93quoted\x94\r".to_vec();
        let unicode = utf16("na\u{ef}ve caf\u{e9} \u{2014} \u{6771}\u{4eac}\r");
        let pieces = [
            (cp1252.len() as u32, (1024u32 * 2) | 0x4000_0000), // compressed at 1024
            ((unicode.len() / 2) as u32, 1200),                 // UTF-16 at 1200
        ];
        let table = clx(&pieces);
        let word = word_stream(
            FLAG_TABLE_1,
            NFIB_WORD97,
            table.len() as u32,
            &[(1024, cp1252), (1200, unicode)],
        );
        let data = build_container(&[("WordDocument", &word), ("1Table", &table)]);

        let r = DocParser.parse(&data, "application/msword").unwrap();
        assert_eq!(
            text_of(&r),
            "Hello \u{201C}quoted\u{201D}\nna\u{ef}ve caf\u{e9} \u{2014} \u{6771}\u{4eac}"
        );
        assert_eq!(
            meta_text(&r, "legacy_parse_strategy").as_deref(),
            Some("structured")
        );
        assert!(r.metadata.get("parser_note").is_none());
    }

    #[test]
    fn table_stream_zero_is_used_when_flag_clear() {
        let body = b"Zero table text\r".to_vec();
        let table = clx(&[(body.len() as u32, (1024u32 * 2) | 0x4000_0000)]);
        let word = word_stream(0, NFIB_WORD97, table.len() as u32, &[(1024, body)]);
        let data = build_container(&[("WordDocument", &word), ("0Table", &table)]);
        let r = DocParser.parse(&data, "application/msword").unwrap();
        assert_eq!(text_of(&r), "Zero table text");
    }

    #[test]
    fn clean_word_text_strips_fields_and_controls() {
        assert_eq!(
            clean_word_text(
                "A \u{13} HYPERLINK \"x\" \u{14}link\u{15} B \u{13}PAGE\u{15}C\u{07}D\u{01}\r"
            ),
            "A link B C\tD"
        );
        // Nested field inside a field's code is hidden with the code.
        assert_eq!(
            clean_word_text("\u{13}outer \u{13}inner\u{14}x\u{15}\u{14}shown\u{15}"),
            "shown"
        );
        assert_eq!(
            clean_word_text("one\u{0B}two\u{0C}three"),
            "one\ntwo\nthree"
        );
    }

    #[test]
    fn clean_word_text_maps_hyphens() {
        // 0x1E non-breaking hyphen is a real hyphen; 0x1F optional hyphen is dropped.
        assert_eq!(clean_word_text("555\u{1E}1234"), "555-1234");
        assert_eq!(clean_word_text("op\u{1F}tional"), "optional");
    }

    #[test]
    fn clean_word_text_ends_table_rows_with_newline() {
        // Cell mark (0x07) then row mark (a second 0x07) ends the row.
        assert_eq!(
            clean_word_text("a\u{07}b\u{07}\u{07}c\u{07}d\u{07}\u{07}"),
            "a\tb\nc\td"
        );
    }

    #[test]
    fn encrypted_doc_reports_encryption() {
        let word = word_stream(FLAG_ENCRYPTED | FLAG_TABLE_1, NFIB_WORD97, 0, &[]);
        let data = build_container(&[("WordDocument", &word)]);
        match DocParser.parse(&data, "application/msword") {
            Err(Error::ParseError(msg)) => {
                assert_eq!(msg, "File is password-protected or encrypted")
            }
            other => panic!("expected encryption error, got {other:?}"),
        }
    }

    #[test]
    fn word6_fib_falls_back_to_byte_scan() {
        let word = word_stream(
            FLAG_TABLE_1,
            0x0065,
            0,
            &[(1024, b"Fallback document text".to_vec())],
        );
        let data = build_container(&[("WordDocument", &word)]);
        let r = DocParser.parse(&data, "application/msword").unwrap();
        assert_eq!(
            meta_text(&r, "legacy_parse_strategy").as_deref(),
            Some("byte_scan")
        );
        assert!(r.metadata.get("parser_note").is_some());
        assert!(text_of(&r).contains("Fallback document text"));
    }

    #[test]
    fn truncated_piece_table_falls_back_to_byte_scan() {
        let body = b"Fallback document text\r".to_vec();
        let table = clx(&[(body.len() as u32, (1024u32 * 2) | 0x4000_0000)]);
        // Claim a CLX far longer than the table stream holds.
        let word = word_stream(FLAG_TABLE_1, NFIB_WORD97, 4096, &[(1024, body)]);
        let data = build_container(&[("WordDocument", &word), ("1Table", &table)]);
        let r = DocParser.parse(&data, "application/msword").unwrap();
        assert_eq!(
            meta_text(&r, "legacy_parse_strategy").as_deref(),
            Some("byte_scan")
        );
        assert!(r.metadata.get("parser_note").is_some());
    }

    #[test]
    fn overlapping_pieces_exceeding_word_stream_fall_back() {
        let body = b"Repeated piece text\r".to_vec();
        // 200 pieces all pointing at the same 20 bytes: 4000 source bytes
        // claimed from a 1044-byte WordDocument stream.
        let pieces: Vec<(u32, u32)> = (0..200)
            .map(|_| (body.len() as u32, (1024u32 * 2) | 0x4000_0000))
            .collect();
        let table = clx(&pieces);
        let word = word_stream(
            FLAG_TABLE_1,
            NFIB_WORD97,
            table.len() as u32,
            &[(1024, body)],
        );
        assert!(pieces.len() * 20 > word.len());
        let data = build_container(&[("WordDocument", &word), ("1Table", &table)]);
        let r = DocParser.parse(&data, "application/msword").unwrap();
        assert_eq!(
            meta_text(&r, "legacy_parse_strategy").as_deref(),
            Some("byte_scan")
        );
    }

    #[test]
    fn clean_word_text_handles_deep_unclosed_field_stack() {
        let mut raw = "\u{13}\u{14}".repeat(200_000);
        raw.push_str(&"x".repeat(200_000));
        assert_eq!(clean_word_text(&raw), "x".repeat(200_000));
    }
}
