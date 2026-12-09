//! PPT (Legacy Microsoft PowerPoint) parser implementation
//!
//! This parser provides basic support for legacy Microsoft PowerPoint .ppt files (OLE2 format).
//! Note: Full PPT parsing is complex due to the proprietary binary format. This implementation
//! provides basic text extraction and metadata where possible.

use crate::core::{Content, Error, ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::utils::security::{FileSizeLimits, validate_file_size};

use super::ole;
use std::collections::HashMap;

/// Parser for Microsoft PowerPoint PPT files (legacy OLE2 format)
///
/// This parser provides basic support for extracting text and metadata from
/// legacy .ppt files. Due to the complexity of the OLE2/PowerPoint binary format,
/// extraction capabilities may be limited compared to modern formats.
pub struct PptParser;

impl Parser for PptParser {
    fn name(&self) -> &str {
        "PptParser"
    }

    fn supported_types(&self) -> &[&str] {
        &["application/vnd.ms-powerpoint", "application/ppt"]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        // Validate file size
        validate_file_size(data, FileSizeLimits::PPT, "PPT")?;

        // Validate OLE2 header
        if !is_ole2_file(data) {
            return Err(Error::ParseError(
                "Invalid PPT file: missing OLE2 header".to_string(),
            ));
        }

        let (content_text, metadata) = match parse_structured(data) {
            Ok((text, slide_count, properties)) => {
                let mut metadata = Metadata::new();
                for (key, value) in properties {
                    metadata.insert(key, value);
                }
                metadata.insert(
                    "slide_count".to_string(),
                    MetadataValue::Number(slide_count as i64),
                );
                metadata.insert(
                    "legacy_parse_strategy".to_string(),
                    MetadataValue::Text("structured".to_string()),
                );
                (text, metadata)
            }
            Err(_reason) => {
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

// Record types (MS-PPT 2.13.24).
const RT_DOCUMENT: u16 = 0x03E8;
const RT_SLIDE: u16 = 0x03EE;
const RT_SLIDE_PERSIST_ATOM: u16 = 0x03F3;
const RT_TEXT_CHARS_ATOM: u16 = 0x0FA0;
const RT_TEXT_BYTES_ATOM: u16 = 0x0FA8;
const RT_SLIDE_LIST_WITH_TEXT: u16 = 0x0FF0;
const RT_USER_EDIT_ATOM: u16 = 0x0FF5;
const RT_CURRENT_USER_ATOM: u16 = 0x0FF6;
const RT_PERSIST_DIRECTORY_ATOM: u16 = 0x1772;
/// recVer value that marks a container record.
const CONTAINER: u16 = 0xF;
/// Deepest container nesting followed before giving up on the structured
/// path (guards the recursive walkers against stack exhaustion).
const MAX_DEPTH: usize = 64;

struct RecordHeader {
    ver: u16,
    instance: u16,
    rec_type: u16,
    len: usize,
}

fn record_header(b: &[u8], off: usize) -> Option<RecordHeader> {
    let ver_instance = ole::read_u16(b, off)?;
    Some(RecordHeader {
        ver: ver_instance & 0x000F,
        instance: ver_instance >> 4,
        rec_type: ole::read_u16(b, off + 2)?,
        len: ole::read_u32(b, off + 4)? as usize,
    })
}

/// Follow Current User → UserEditAtom chain → PersistDirectoryAtoms to the
/// live DocumentContainer, so records left behind by incremental saves are
/// ignored. Returns its offset and the persist-ID → offset map.
fn find_live_document(current_user: &[u8], ppt: &[u8]) -> Option<(usize, HashMap<u32, usize>)> {
    if record_header(current_user, 0)?.rec_type != RT_CURRENT_USER_ATOM {
        return None;
    }
    let mut edit = ole::read_u32(current_user, 8 + 8)? as usize; // offsetToCurrentEdit
    let mut persist: HashMap<u32, usize> = HashMap::new();
    let mut doc_ref = None;
    let mut hops = 0;
    // Distinct edits have disjoint directories, so a well-formed chain never
    // scans more directory bytes than the stream holds.
    let mut dir_budget = ppt.len();
    while edit != 0 && hops < 1024 {
        hops += 1;
        if record_header(ppt, edit)?.rec_type != RT_USER_EDIT_ATOM {
            return None;
        }
        let body = edit + 8;
        // The newest edit is visited first; its docPersistIdRef wins.
        doc_ref.get_or_insert(ole::read_u32(ppt, body + 16)?);
        let last_edit = ole::read_u32(ppt, body + 8)? as usize;
        let dir_off = ole::read_u32(ppt, body + 12)? as usize;
        let dir = record_header(ppt, dir_off)?;
        if dir.rec_type != RT_PERSIST_DIRECTORY_ATOM {
            return None;
        }
        dir_budget = dir_budget.checked_sub(dir.len)?;
        let mut p = dir_off + 8;
        let end = p.checked_add(dir.len).filter(|&e| e <= ppt.len())?;
        while p + 4 <= end {
            let entry = ole::read_u32(ppt, p)?;
            let first_id = entry & 0x000F_FFFF;
            let count = (entry >> 20) as usize;
            p += 4;
            for k in 0..count {
                let off = ole::read_u32(ppt, p + k * 4)? as usize;
                // Newer edits were recorded first; keep them.
                persist.entry(first_id + k as u32).or_insert(off);
            }
            p += count * 4;
        }
        edit = last_edit;
    }
    let doc_off = *persist.get(&doc_ref?)?;
    Some((doc_off, persist))
}

/// Offset of the last top-level DocumentContainer in the stream.
fn last_document_container(ppt: &[u8]) -> Option<usize> {
    let mut off = 0;
    let mut last = None;
    while let Some(h) = record_header(ppt, off) {
        if h.rec_type == RT_DOCUMENT && h.ver == CONTAINER {
            last = Some(off);
        }
        off = match off.checked_add(8 + h.len) {
            Some(next) if next <= ppt.len() => next,
            _ => break,
        };
    }
    last
}

struct SlideText {
    persist_id: Option<u32>,
    lines: Vec<String>,
}

fn decode_text_atom(rec_type: u16, payload: &[u8]) -> String {
    if rec_type == RT_TEXT_CHARS_ATOM {
        ole::decode_utf16le(payload)
    } else {
        // TextBytesAtom stores the low byte of each UTF-16 code unit.
        payload.iter().map(|&b| char::from(b)).collect()
    }
}

fn split_lines(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(['\r', '\n', '\u{0B}'])
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .map(String::from)
}

/// Walk records in `[start, end)`, collecting slide text from the
/// slides SlideListWithText (instance 0).
fn walk_slide_lists(
    b: &[u8],
    start: usize,
    end: usize,
    in_slides: bool,
    depth: usize,
    slides: &mut Vec<SlideText>,
) -> std::result::Result<(), String> {
    if depth > MAX_DEPTH {
        return Err("records nested too deeply".to_string());
    }
    let mut off = start;
    while off < end {
        let h = record_header(b, off).ok_or("truncated record header")?;
        let body = off + 8;
        let next = body
            .checked_add(h.len)
            .filter(|&n| n <= end)
            .ok_or_else(|| format!("record 0x{:04X} at {off} overruns its parent", h.rec_type))?;
        let payload = &b[body..next];
        match h.rec_type {
            RT_SLIDE_LIST_WITH_TEXT if h.ver == CONTAINER => {
                walk_slide_lists(b, body, next, h.instance == 0, depth + 1, slides)?
            }
            RT_SLIDE_PERSIST_ATOM if in_slides => slides.push(SlideText {
                persist_id: ole::read_u32(payload, 0),
                lines: Vec::new(),
            }),
            RT_TEXT_CHARS_ATOM | RT_TEXT_BYTES_ATOM if in_slides => {
                if slides.is_empty() {
                    slides.push(SlideText {
                        persist_id: None,
                        lines: Vec::new(),
                    });
                }
                let text = decode_text_atom(h.rec_type, payload);
                if let Some(slide) = slides.last_mut() {
                    slide.lines.extend(split_lines(&text));
                }
            }
            _ if h.ver == CONTAINER => walk_slide_lists(b, body, next, false, depth + 1, slides)?,
            _ => {}
        }
        off = next;
    }
    Ok(())
}

/// All text atoms, up to `MAX_DEPTH` deep, inside the Slide container at
/// `off`, which is charged against `budget` (bytes of Slide containers that
/// may still be walked). `Err` means the budget is exhausted.
fn slide_container_text(
    b: &[u8],
    off: usize,
    budget: &mut usize,
) -> std::result::Result<Vec<String>, String> {
    let Some(h) = record_header(b, off).filter(|h| h.rec_type == RT_SLIDE && h.ver == CONTAINER)
    else {
        return Ok(Vec::new());
    };
    let body = off + 8;
    let Some(end) = body.checked_add(h.len).filter(|&e| e <= b.len()) else {
        return Ok(Vec::new());
    };
    *budget = budget
        .checked_sub(h.len)
        .ok_or("slide containers exceed the stream size")?;
    let mut lines = Vec::new();
    match collect_text_atoms(b, body, end, 0, &mut lines) {
        Some(()) => Ok(lines),
        None => Ok(Vec::new()),
    }
}

fn collect_text_atoms(
    b: &[u8],
    start: usize,
    end: usize,
    depth: usize,
    lines: &mut Vec<String>,
) -> Option<()> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut off = start;
    while off < end {
        let h = record_header(b, off)?;
        let body = off + 8;
        let next = body.checked_add(h.len).filter(|&n| n <= end)?;
        match h.rec_type {
            RT_TEXT_CHARS_ATOM | RT_TEXT_BYTES_ATOM => {
                lines.extend(split_lines(&decode_text_atom(h.rec_type, &b[body..next])))
            }
            _ if h.ver == CONTAINER => collect_text_atoms(b, body, next, depth + 1, lines)?,
            _ => {}
        }
        off = next;
    }
    Some(())
}

fn collect_slides(
    ppt: &[u8],
    doc_off: usize,
    persist: &HashMap<u32, usize>,
) -> std::result::Result<Vec<SlideText>, String> {
    let h = record_header(ppt, doc_off).ok_or("truncated DocumentContainer header")?;
    if h.rec_type != RT_DOCUMENT || h.ver != CONTAINER {
        return Err("expected a DocumentContainer".to_string());
    }
    let end = (doc_off + 8)
        .checked_add(h.len)
        .filter(|&e| e <= ppt.len())
        .ok_or("DocumentContainer overruns the stream")?;
    let mut slides = Vec::new();
    walk_slide_lists(ppt, doc_off + 8, end, false, 0, &mut slides)?;
    // Some writers keep slide text only in the slide's own drawing. Distinct
    // slides have disjoint containers, so walking more container bytes than
    // the stream holds means slides share one (output amplification).
    let mut budget = ppt.len();
    for slide in &mut slides {
        if slide.lines.is_empty()
            && let Some(&off) = slide.persist_id.and_then(|id| persist.get(&id))
        {
            slide.lines = slide_container_text(ppt, off, &mut budget)?;
        }
    }
    Ok(slides)
}

/// Slide text, slide count and SummaryInformation properties.
type StructuredPpt = (String, usize, Vec<(String, MetadataValue)>);

/// Slide text, slide count and SummaryInformation via the real PPT records.
fn parse_structured(data: &[u8]) -> std::result::Result<StructuredPpt, String> {
    let mut cf = ole::open(data).map_err(|e| e.to_string())?;
    let ppt = ole::read_stream(&mut cf, "PowerPoint Document")
        .ok_or("missing PowerPoint Document stream")?;
    let live =
        ole::read_stream(&mut cf, "Current User").and_then(|user| find_live_document(&user, &ppt));
    let (doc_off, persist) = match live {
        Some(found) => found,
        None => (
            last_document_container(&ppt).ok_or("no DocumentContainer")?,
            HashMap::new(),
        ),
    };
    let slides = collect_slides(&ppt, doc_off, &persist)?;
    if slides.iter().all(|s| s.lines.is_empty()) {
        return Err("no slide text".to_string());
    }
    let text = slides
        .iter()
        .enumerate()
        .map(|(i, s)| format!("--- Slide {} ---\n{}", i + 1, s.lines.join("\n")))
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok((text, slides.len(), ole::summary_info(&mut cf)))
}

/// Extract text content from PPT file
///
/// This is a basic implementation that attempts to extract readable text
/// from the OLE2 structure. Full PPT parsing would require a complete
/// implementation of the PowerPoint Binary File Format specification.
fn extract_text(data: &[u8]) -> Result<String> {
    // For now, we'll implement a basic text extraction strategy
    // A full implementation would parse the OLE2 structure and extract
    // the PowerPoint Document stream, then parse the various record types
    // to reconstruct slide text.

    // Basic approach: scan for readable text sequences
    let text = extract_readable_text(data);

    if text.trim().is_empty() {
        return Err(Error::ParseError(
            "Unable to extract text from PPT file. Full PPT parsing requires complex OLE2 structure analysis.".to_string(),
        ));
    }

    Ok(text)
}

/// Extract readable ASCII/UTF-8 text from binary data
///
/// This is a fallback method that scans for readable text sequences.
/// It's not perfect but can extract some content from PPT files.
fn extract_readable_text(data: &[u8]) -> String {
    let mut text = String::new();
    let mut current_word = Vec::new();
    let mut slide_number = 0;
    let mut last_was_slide_marker = false;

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
                        // Check if this might be a new slide (heuristic)
                        if should_add_slide_separator(&s, &text, last_was_slide_marker) {
                            slide_number += 1;
                            if slide_number > 1 {
                                text.push_str("\n\n--- Slide ");
                                text.push_str(&slide_number.to_string());
                                text.push_str(" ---\n");
                            } else {
                                text.push_str("--- Slide 1 ---\n");
                            }
                            last_was_slide_marker = true;
                        } else {
                            last_was_slide_marker = false;
                        }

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

    // Filter out common binary patterns
    if s.contains("Microsoft") && s.len() < 20 {
        return false; // Likely metadata, not content
    }

    // Count alphabetic characters
    let alpha_count = s.chars().filter(|c| c.is_alphabetic()).count();
    let total_chars = s.chars().count();

    // At least 50% should be alphabetic for it to be considered text
    alpha_count as f32 / total_chars as f32 >= 0.5
}

/// Heuristic to determine if we should add a slide separator
fn should_add_slide_separator(s: &str, current_text: &str, last_was_marker: bool) -> bool {
    // Don't add consecutive markers
    if last_was_marker {
        return false;
    }

    // If we have substantial text already and find a title-like string
    if current_text.len() > 100 && s.len() > 10 && s.len() < 100 {
        // Check if it looks like a title (starts with capital, no lowercase at start)
        let first_char = s.chars().next();
        if let Some(c) = first_char
            && c.is_uppercase()
            && !s.contains("  ")
        {
            return true;
        }
    }

    false
}

/// Extract metadata from PPT file
///
/// Attempts to extract basic metadata from the OLE2 structure.
/// This includes document properties if available.
fn extract_metadata(data: &[u8]) -> Result<Metadata> {
    let mut metadata = Metadata::new();

    // Add a note about limited support
    metadata.insert(
        "parser_note".to_string(),
        MetadataValue::Text(
            "Basic PPT support - full parsing requires OLE2 structure analysis".to_string(),
        ),
    );

    // Try to extract basic properties from OLE2 structure
    if let Ok(ole_metadata) = extract_ole2_metadata(data) {
        // Merge OLE2 metadata into our metadata
        for (key, value) in ole_metadata {
            metadata.insert(key, value);
        }
    }

    // Try to estimate slide count from the data
    if let Some(slide_count) = estimate_slide_count(data) {
        metadata.insert(
            "slide_count".to_string(),
            MetadataValue::Number(slide_count as i64),
        );
    }

    Ok(metadata)
}

/// Estimate the number of slides in the presentation
///
/// This is a heuristic approach that looks for slide-related markers
/// in the binary data.
fn estimate_slide_count(data: &[u8]) -> Option<usize> {
    // Look for PowerPoint slide markers in the binary data
    // This is a simplified heuristic approach

    let mut slide_markers = 0;

    // Search for common slide-related byte patterns
    // PowerPoint files often have specific record types for slides
    for i in 0..data.len().saturating_sub(4) {
        // Look for slide record markers (this is a simplified check)
        // Real implementation would parse the OLE2 structure properly
        if data[i] == 0x0F && data[i + 1] == 0x00 {
            // Potential slide marker
            slide_markers += 1;
        }
    }

    // If we found markers, estimate slides (with some filtering)
    if slide_markers > 0 {
        // Typically there are multiple markers per slide, so divide by a factor
        let estimated = (slide_markers / 10).max(1);
        Some(estimated.min(1000)) // Cap at reasonable maximum
    } else {
        None
    }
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
    // This is a heuristic approach that works for many PPT files

    // Try to find title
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
        let parser = PptParser;
        let types = parser.supported_types();
        assert!(types.contains(&"application/vnd.ms-powerpoint"));
        assert!(types.contains(&"application/ppt"));
    }

    #[test]
    fn test_parser_name() {
        let parser = PptParser;
        assert_eq!(parser.name(), "PptParser");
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
        assert!(is_likely_text("Presentation Title"));
        assert!(!is_likely_text("123"));
        assert!(!is_likely_text("!!!"));
        assert!(!is_likely_text("ab")); // Too short
    }

    use crate::parsers::document::ole::test_support::build_container;

    fn rec(ver: u16, instance: u16, rec_type: u16, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(((instance << 4) | ver).to_le_bytes());
        out.extend(rec_type.to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    fn container(rec_type: u16, instance: u16, children: &[Vec<u8>]) -> Vec<u8> {
        rec(0xF, instance, rec_type, &children.concat())
    }

    fn slide_persist(persist_id: u32) -> Vec<u8> {
        let mut body = persist_id.to_le_bytes().to_vec();
        body.extend([0u8; 16]);
        rec(0, 0, 0x03F3, &body)
    }

    fn text_chars(s: &str) -> Vec<u8> {
        let body: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        rec(0, 0, 0x0FA0, &body)
    }

    fn text_bytes(s: &[u8]) -> Vec<u8> {
        rec(0, 0, 0x0FA8, s)
    }

    fn document(slide_list: &[Vec<u8>]) -> Vec<u8> {
        container(0x03E8, 0, &[container(0x0FF0, 0, slide_list)])
    }

    /// Append a PersistDirectoryAtom and a UserEditAtom to `ppt` and return
    /// (PowerPoint Document stream, Current User stream).
    fn finish(mut ppt: Vec<u8>, persist: &[(u32, u32)], doc_persist_id: u32) -> (Vec<u8>, Vec<u8>) {
        let dir_off = ppt.len() as u32;
        let mut dir = Vec::new();
        for (id, off) in persist {
            dir.extend((id | (1 << 20)).to_le_bytes()); // one offset per entry
            dir.extend(off.to_le_bytes());
        }
        ppt.extend(rec(0, 0, 0x1772, &dir));

        let edit_off = ppt.len() as u32;
        let mut edit = Vec::new();
        edit.extend(0u32.to_le_bytes()); // lastSlideIdRef
        edit.extend([0u8; 4]); // version, minorVersion, majorVersion
        edit.extend(0u32.to_le_bytes()); // offsetLastEdit: no earlier edit
        edit.extend(dir_off.to_le_bytes()); // offsetPersistDirectory
        edit.extend(doc_persist_id.to_le_bytes()); // docPersistIdRef
        edit.extend([0u8; 8]); // persistIdSeed, lastView, unused
        ppt.extend(rec(0, 0, 0x0FF5, &edit));

        let mut user = Vec::new();
        user.extend(20u32.to_le_bytes()); // size
        user.extend(0xE391_C05Fu32.to_le_bytes()); // headerToken
        user.extend(edit_off.to_le_bytes()); // offsetToCurrentEdit
        user.extend([0u8; 8]);
        (ppt, rec(0, 0, 0x0FF6, &user))
    }

    fn parse(ppt: &[u8], current_user: &[u8]) -> ExtractionResult {
        let data = build_container(&[("Current User", current_user), ("PowerPoint Document", ppt)]);
        PptParser
            .parse(&data, "application/vnd.ms-powerpoint")
            .unwrap()
    }

    fn text_of(r: &ExtractionResult) -> &str {
        match &r.content {
            Content::Text(t) => t,
            other => panic!("expected text, got {other:?}"),
        }
    }

    fn strategy(r: &ExtractionResult) -> Option<&str> {
        match r.metadata.get("legacy_parse_strategy") {
            Some(MetadataValue::Text(s)) => Some(s),
            _ => None,
        }
    }

    #[test]
    fn slide_list_text_becomes_slide_blocks() {
        let doc = document(&[
            slide_persist(2),
            text_chars("Title one\rLine two"),
            slide_persist(3),
            text_bytes(b"Caf\xe9 slide"),
        ]);
        let (ppt, user) = finish(doc, &[(1, 0)], 1);
        let r = parse(&ppt, &user);
        assert_eq!(
            text_of(&r),
            "--- Slide 1 ---\nTitle one\nLine two\n\n--- Slide 2 ---\nCaf\u{e9} slide"
        );
        assert_eq!(
            r.metadata.get("slide_count"),
            Some(&MetadataValue::Number(2))
        );
        assert_eq!(strategy(&r), Some("structured"));
        assert!(r.metadata.get("parser_note").is_none());
    }

    #[test]
    fn persist_directory_selects_live_document_over_stale_one() {
        let stale = document(&[slide_persist(2), text_bytes(b"Stale text")]);
        let live = document(&[slide_persist(2), text_bytes(b"Live text")]);
        let live_off = stale.len() as u32;
        let (ppt, user) = finish([stale, live].concat(), &[(1, live_off)], 1);
        let r = parse(&ppt, &user);
        assert!(text_of(&r).contains("Live text"));
        assert!(!text_of(&r).contains("Stale text"));
        assert_eq!(
            r.metadata.get("slide_count"),
            Some(&MetadataValue::Number(1))
        );
    }

    #[test]
    fn slide_without_list_text_reads_its_slide_container() {
        let doc = document(&[slide_persist(2)]);
        let slide = container(
            0x03EE,
            0,
            &[container(
                0x040C,
                0,
                &[container(
                    0xF002,
                    0,
                    &[container(0xF00D, 0, &[text_bytes(b"Drawn text")])],
                )],
            )],
        );
        let slide_off = doc.len() as u32;
        let (ppt, user) = finish([doc, slide].concat(), &[(1, 0), (2, slide_off)], 1);
        let r = parse(&ppt, &user);
        assert_eq!(text_of(&r), "--- Slide 1 ---\nDrawn text");
    }

    #[test]
    fn missing_current_user_uses_last_document_container() {
        let stale = document(&[slide_persist(2), text_bytes(b"Stale text")]);
        let live = document(&[slide_persist(2), text_bytes(b"Last container text")]);
        let ppt = [stale, live].concat();
        let data = build_container(&[("PowerPoint Document", &ppt)]);
        let r = PptParser
            .parse(&data, "application/vnd.ms-powerpoint")
            .unwrap();
        assert_eq!(text_of(&r), "--- Slide 1 ---\nLast container text");
    }

    #[test]
    fn overrunning_record_falls_back_to_byte_scan() {
        let mut doc = document(&[slide_persist(2), text_bytes(b"Fallback slide text")]);
        let bogus_len = (doc.len() as u32) * 4;
        doc[4..8].copy_from_slice(&bogus_len.to_le_bytes()); // DocumentContainer overruns the stream
        let (ppt, user) = finish(doc, &[(1, 0)], 1);
        let r = parse(&ppt, &user);
        assert_eq!(strategy(&r), Some("byte_scan"));
        assert!(r.metadata.get("parser_note").is_some());
        assert!(text_of(&r).contains("Fallback"));
    }

    /// `depth` empty containers, each nested in the previous one.
    fn nested(depth: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(depth * 8);
        for i in 0..depth {
            let len = ((depth - 1 - i) * 8) as u32;
            out.extend(rec(0xF, 0, 0x040C, &[]).get(..4).unwrap());
            out.extend(len.to_le_bytes());
        }
        out
    }

    #[test]
    fn shared_slide_container_cannot_amplify_output() {
        // 200 slides all point at one Slide container; re-reading it for each
        // would produce far more text than the stream holds.
        let list: Vec<Vec<u8>> = (0..200).map(|_| slide_persist(2)).collect();
        let doc = document(&list);
        let slide = container(
            0x03EE,
            0,
            &[text_bytes(&b"Amplified slide text ".repeat(20))],
        );
        let slide_off = doc.len() as u32;
        let (ppt, user) = finish([doc, slide].concat(), &[(1, 0), (2, slide_off)], 1);
        let r = parse(&ppt, &user);
        assert_eq!(strategy(&r), Some("byte_scan"));
        assert!(text_of(&r).len() < ppt.len());
    }

    #[test]
    fn deeply_nested_document_records_fall_back() {
        let list = container(
            0x0FF0,
            0,
            &[slide_persist(2), text_bytes(b"Deep fallback text")],
        );
        let doc = rec(0xF, 0, 0x03E8, &[list, nested(100_000)].concat());
        let (ppt, user) = finish(doc, &[(1, 0)], 1);
        let r = parse(&ppt, &user);
        assert_eq!(strategy(&r), Some("byte_scan"));
        assert!(text_of(&r).contains("Deep fallback text"));
    }

    #[test]
    fn deeply_nested_slide_container_falls_back() {
        let doc = document(&[slide_persist(2), rec(0, 0, 0x0001, b"Deep slide fallback")]);
        let slide = rec(
            0xF,
            0,
            0x03EE,
            &[nested(100_000), text_bytes(b"Unreached")].concat(),
        );
        let slide_off = doc.len() as u32;
        let (ppt, user) = finish([doc, slide].concat(), &[(1, 0), (2, slide_off)], 1);
        let r = parse(&ppt, &user);
        assert_eq!(strategy(&r), Some("byte_scan"));
    }

    #[test]
    fn self_referencing_edit_chain_terminates() {
        let doc = document(&[slide_persist(2), text_bytes(b"Looped edit text")]);
        let (mut ppt, user) = finish(doc, &[(1, 0)], 1);
        // Point the UserEditAtom's offsetLastEdit at itself.
        let edit_off = ppt.len() - 8 - 28;
        let self_off = (edit_off as u32).to_le_bytes();
        ppt[edit_off + 8 + 8..edit_off + 8 + 12].copy_from_slice(&self_off);
        let r = parse(&ppt, &user);
        assert!(text_of(&r).contains("Looped edit text"));
    }
}
