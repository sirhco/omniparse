//! End-to-end coverage for every committed fixture format.
//!
//! Each test runs the full `extract_from_path` pipeline (detect → dispatch →
//! parse) against a file in `test_data/`, so a detection regression shows up
//! here even when the parser's own unit tests (which pass a MIME type
//! explicitly) still pass.
//!
//! Fixtures are required: a missing file fails the test rather than silently
//! skipping it. Regenerate them with:
//!
//! ```sh
//! cargo run --example create_test_fixtures       # xlsx, pptx, encrypted/corrupted xlsx
//! cargo run --example create_phase3_fixtures     # ods, odp
//! cargo run --example create_coverage_fixtures   # html, css, rtf, md, svg, webp, mp3
//! scripts/make_legacy_fixtures.sh                # doc, ppt, xls (needs LibreOffice)
//! python3 scripts/make_gzip_fixtures.py          # .tar.gz, .csv.gz
//! cargo run --example create_msg_fixture         # msg
//! (test_data/document/sample.eml is written by hand)
//! ```

use omniparse::core::{Content, ExtractionResult, MetadataValue};
use omniparse::extract_from_path;
use std::path::Path;

fn extract(path: &str) -> ExtractionResult {
    assert!(
        Path::new(path).exists(),
        "missing fixture {path}; see the header of tests/fixture_coverage_test.rs to regenerate"
    );
    extract_from_path(path).unwrap_or_else(|e| panic!("extracting {path} failed: {e}"))
}

fn text(result: &ExtractionResult) -> &str {
    match &result.content {
        Content::Text(t) => t,
        other => panic!("expected text content, got {other:?}"),
    }
}

fn meta_text<'a>(result: &'a ExtractionResult, key: &str) -> &'a str {
    match result.metadata.get(key) {
        Some(MetadataValue::Text(s)) => s,
        other => panic!("metadata {key:?}: expected Text, got {other:?}"),
    }
}

fn meta_num(result: &ExtractionResult, key: &str) -> i64 {
    match result.metadata.get(key) {
        Some(MetadataValue::Number(n)) => *n,
        other => panic!("metadata {key:?}: expected Number, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Text formats
// ---------------------------------------------------------------------------

#[test]
fn html_fixture() {
    let r = extract("test_data/text/sample.html");
    assert_eq!(r.mime_type, "text/html");
    let t = text(&r);
    assert!(t.contains("Main Heading"));
    assert!(t.contains("List item beta"));
    assert!(
        !t.contains("console.log"),
        "script contents leaked into text"
    );
    assert!(!t.contains("color: red"), "style contents leaked into text");

    assert_eq!(meta_text(&r, "title"), "Omniparse Sample Page");
    assert_eq!(meta_text(&r, "author"), "Test Author");
    assert_eq!(
        meta_text(&r, "description"),
        "A sample HTML page for omniparse tests"
    );
    assert_eq!(meta_text(&r, "keywords"), "omniparse, html, fixture");
    assert_eq!(meta_text(&r, "language"), "en");
    assert_eq!(meta_text(&r, "og_title"), "Sample OG Title");
    assert_eq!(meta_text(&r, "twitter_card"), "summary");
    assert_eq!(meta_text(&r, "canonical_url"), "https://example.com/sample");
    assert_eq!(meta_num(&r, "heading_h1_count"), 1);
    assert_eq!(meta_num(&r, "heading_h2_count"), 2);
}

#[test]
fn css_fixture() {
    let r = extract("test_data/text/sample.css");
    assert_eq!(r.mime_type, "text/css");
    assert!(text(&r).contains("font-family"));
    // body {} / h1, h2 {} / .container > .item {}
    assert_eq!(meta_num(&r, "rule_count"), 3);
    // body, h1, h2, `.container > .item`
    assert_eq!(meta_num(&r, "selector_count"), 4);
    assert_eq!(meta_text(&r, "imports"), "base.css");
}

#[test]
fn rtf_fixture() {
    let r = extract("test_data/text/sample.rtf");
    assert_eq!(r.mime_type, "application/rtf");
    let t = text(&r);
    assert!(t.contains("Hello from the sample RTF document."));
    assert!(t.contains("Second line of RTF text."));
    assert!(!t.contains("\\par"), "RTF control words leaked into text");
    assert_eq!(meta_text(&r, "title"), "Sample RTF Document");
    assert_eq!(meta_text(&r, "author"), "Test Author");
    assert_eq!(meta_text(&r, "subject"), "Fixture Subject");
}

#[test]
fn plain_text_fixture() {
    // First line is "Hello, World!": the comma must not make this CSV.
    let r = extract("test_data/text/sample.txt");
    assert_eq!(r.mime_type, "text/plain");
    assert!(text(&r).starts_with("Hello, World!"));
}

#[test]
fn csv_fixture() {
    let r = extract("test_data/text/sample.csv");
    assert_eq!(r.mime_type, "text/csv");
    assert!(text(&r).contains("Alice"));
}

#[cfg(feature = "markdown")]
#[test]
fn markdown_fixture_is_detected_by_extension() {
    let r = extract("test_data/text/sample.md");
    assert_eq!(
        r.mime_type, "text/markdown",
        ".md files must reach the Markdown parser, not the plain-text one"
    );
    assert!(text(&r).contains("introductory paragraph"));
    assert_eq!(r.metadata.title(), Some("Sample Markdown"));
    assert_eq!(meta_num(&r, "heading_h1_count"), 1);
    assert_eq!(meta_num(&r, "heading_h2_count"), 1);
    assert_eq!(meta_num(&r, "code_block_count"), 1);
    assert_eq!(meta_num(&r, "link_count"), 1);
}

/// Only `text/*` extension types may refine a plain-text content guess, so
/// prose saved with a non-text extension keeps extracting as plain text
/// instead of being routed to a parser that would reject it.
#[test]
fn prose_with_json_extension_stays_plain_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.json");
    std::fs::write(&path, "just some notes that are not json\nsecond line\n").unwrap();
    let r = extract_from_path(&path).unwrap();
    assert_eq!(r.mime_type, "text/plain");
}

// ---------------------------------------------------------------------------
// Office / OpenDocument
// ---------------------------------------------------------------------------

#[test]
fn xlsx_fixture() {
    let r = extract("test_data/document/sample.xlsx");
    assert_eq!(
        r.mime_type,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    let t = text(&r);
    assert!(t.contains("=== Sheet: Sales Data ==="));
    assert!(t.contains("Laptop,5,999.99"));
    assert!(t.contains("Total Revenue,5254.95"));
    assert_eq!(meta_num(&r, "sheet_count"), 2);
    assert_eq!(meta_text(&r, "sheet_names"), "Sales Data, Summary");
    assert_eq!(meta_num(&r, "total_rows"), 4);
    assert_eq!(meta_num(&r, "max_columns"), 3);
}

#[test]
fn pptx_fixture() {
    let r = extract("test_data/document/sample.pptx");
    assert_eq!(
        r.mime_type,
        "application/vnd.openxmlformats-officedocument.presentationml.presentation"
    );
    let t = text(&r);
    assert!(t.contains("--- Slide 1 ---"));
    assert!(t.contains("Point 3: Conclusion"));
    assert!(t.contains("Speaker notes for slide 1"));
    assert_eq!(meta_num(&r, "slide_count"), 2);
    assert_eq!(
        r.metadata.get("has_notes"),
        Some(&MetadataValue::Boolean(true))
    );
    assert_eq!(meta_text(&r, "title"), "Test Presentation");
    assert_eq!(meta_text(&r, "author"), "Test Presenter");
}

#[test]
fn ods_fixture() {
    let r = extract("test_data/document/sample.ods");
    assert_eq!(
        r.mime_type,
        "application/vnd.oasis.opendocument.spreadsheet"
    );
    let t = text(&r);
    assert!(t.contains("Alice,30,New York"));
    assert!(t.contains("Gadget,29.99"));
    assert_eq!(meta_num(&r, "table_count"), 2);
    assert_eq!(meta_text(&r, "table_names"), "Sheet1, Sheet2");
    assert_eq!(meta_text(&r, "title"), "Sample ODS Spreadsheet");
}

#[test]
fn odp_fixture() {
    let r = extract("test_data/document/sample.odp");
    assert_eq!(
        r.mime_type,
        "application/vnd.oasis.opendocument.presentation"
    );
    let t = text(&r);
    assert!(t.contains("--- Slide 3 ---"));
    assert!(t.contains("Questions?"));
    assert_eq!(meta_num(&r, "slide_count"), 3);
    assert_eq!(meta_text(&r, "title"), "Test Presentation");
}

#[test]
fn doc_fixture() {
    let r = extract("test_data/document/sample.doc");
    assert_eq!(r.mime_type, "application/msword");
    let t = text(&r);
    for expected in [
        "First paragraph of the legacy Word fixture.",
        "Unicode check: na\u{ef}ve caf\u{e9} \u{2014} \u{6771}\u{4eac}",
        "project documentation",
        "Final paragraph with plain ASCII text.",
    ] {
        assert!(t.contains(expected), "missing {expected:?} in {t:?}");
    }
    assert!(
        !t.contains("HYPERLINK"),
        "field code leaked into text: {t:?}"
    );
    assert!(
        !t.chars()
            .any(|c| ('\u{0}'..='\u{8}').contains(&c) || ('\u{B}'..='\u{1F}').contains(&c)),
        "control character in {t:?}"
    );
    assert_eq!(meta_text(&r, "title"), "Legacy Word Fixture");
    assert_eq!(meta_text(&r, "legacy_parse_strategy"), "structured");
}

#[test]
fn doc_table_fixture_keeps_rows_and_empty_cells() {
    // Rows a|(empty)|c, d|e|(empty), g|h|i: one line per row, cells
    // separated by tabs, empty cells kept so columns line up.
    let r = extract("test_data/document/table.doc");
    assert_eq!(meta_text(&r, "legacy_parse_strategy"), "structured");
    assert_eq!(
        text(&r),
        "Before the table.\na\t\tc\nd\te\t\ng\th\ti\nAfter the table."
    );
}

#[test]
fn ppt_fixture() {
    let r = extract("test_data/document/sample.ppt");
    assert_eq!(r.mime_type, "application/vnd.ms-powerpoint");
    let t = text(&r);
    for expected in [
        "--- Slide 1 ---",
        "Welcome to Our Presentation",
        "Point 3: Conclusion",
        "--- Slide 3 ---",
        "Questions?",
    ] {
        assert!(t.contains(expected), "missing {expected:?} in {t:?}");
    }
    assert_eq!(meta_num(&r, "slide_count"), 3);
    assert_eq!(meta_text(&r, "legacy_parse_strategy"), "structured");
}

#[test]
fn msg_rtf_body_fixture() {
    let r = extract("test_data/document/sample_rtf_body.msg");
    assert_eq!(r.mime_type, "application/vnd.ms-outlook");
    assert_eq!(meta_text(&r, "subject"), "Q4 report (RTF body)");
    assert_eq!(meta_text(&r, "body_format"), "rtf");
    let t = text(&r);
    assert!(
        t.contains("The Q4 report is attached \u{2013} revenue grew 12% over Q3."),
        "{t}"
    );
    assert!(
        t.contains("The caf\u{e9} r\u{e9}sum\u{e9} is in the Q4 folder\u{2019}s notes."),
        "{t}"
    );
    assert!(t.contains("Alice"), "{t}");
}

#[test]
fn msg_fixture() {
    let r = extract("test_data/document/sample.msg");
    assert_eq!(r.mime_type, "application/vnd.ms-outlook");
    assert_eq!(meta_text(&r, "subject"), "Quarterly report – Q4 ✓");
    assert_eq!(meta_text(&r, "from"), "Alice Example <alice@example.com>");
    assert_eq!(meta_text(&r, "to"), "Bob Example <bob@example.com>");
    assert_eq!(meta_text(&r, "cc"), "Carol Example <carol@example.com>");
    assert_eq!(meta_num(&r, "recipient_count"), 2);
    assert_eq!(meta_num(&r, "attachment_count"), 1);
    assert_eq!(
        r.metadata.created(),
        Some("2026-12-01T10:00:00Z".parse().unwrap())
    );
    let t = text(&r);
    assert!(
        t.starts_with("From: Alice Example <alice@example.com>\n"),
        "{t}"
    );
    assert!(t.contains("Revenue grew 12% over Q3."), "{t}");
    assert!(t.contains("- q4-report.csv (30 bytes)"), "{t}");
}

#[test]
fn eml_fixture() {
    let r = extract("test_data/document/sample.eml");
    assert_eq!(r.mime_type, "message/rfc822");
    assert_eq!(meta_text(&r, "subject"), "Quarterly report – Q4 ✓");
    assert_eq!(meta_text(&r, "from"), "Alice Example <alice@example.com>");
    assert_eq!(meta_text(&r, "to"), "Bob Example <bob@example.org>");
    assert_eq!(meta_text(&r, "cc"), "Carol Example <carol@example.org>");
    assert_eq!(meta_num(&r, "recipient_count"), 2);
    assert_eq!(meta_num(&r, "attachment_count"), 1);
    let t = text(&r);
    assert!(
        t.starts_with("From: Alice Example <alice@example.com>\n"),
        "{t}"
    );
    assert!(t.contains("Revenue grew 12% over Q3 – see the"), "{t}");
    assert!(t.contains("- q4-report.csv (30 bytes)"), "{t}");
}

#[test]
fn xls_fixture() {
    let r = extract("test_data/document/sample.xls");
    assert_eq!(r.mime_type, "application/vnd.ms-excel");
    let t = text(&r);
    assert!(t.contains("Alice,30,New York"), "{t}");
    assert!(t.contains("Gadget,29.99"), "{t}");
    assert_eq!(meta_num(&r, "sheet_count"), 2);
}

#[test]
fn encrypted_and_corrupted_xlsx_fail_cleanly() {
    for path in [
        "test_data/document/encrypted.xlsx",
        "test_data/document/corrupted.xlsx",
    ] {
        assert!(Path::new(path).exists(), "missing fixture {path}");
        let err = extract_from_path(path)
            .err()
            .unwrap_or_else(|| panic!("{path} should fail to extract, not return content"));
        // Must come from the XLSX parser, not the DOCX one.
        assert!(
            !err.to_string().contains("document.xml"),
            "{path} was routed to the DOCX parser: {err}"
        );
    }
}

#[test]
fn zip_fixture() {
    let r = extract("test_data/archive/sample.zip");
    assert_eq!(r.mime_type, "application/zip");
    assert_eq!(meta_num(&r, "file_count"), 2);
}

#[test]
fn gzip_tar_fixture_lists_the_tar_inside() {
    let r = extract("test_data/archive/sample.tar.gz");
    assert_eq!(r.mime_type, "application/gzip");
    assert_eq!(meta_text(&r, "compression"), "gzip");
    assert_eq!(meta_text(&r, "inner_mime_type"), "application/x-tar");
    assert_eq!(meta_text(&r, "original_filename"), "sample.tar");
    assert_eq!(meta_num(&r, "file_count"), 4);
    assert!(text(&r).contains("file1.txt"));
}

#[test]
fn gzip_csv_fixture_is_parsed_as_csv_by_its_inner_name() {
    let r = extract("test_data/archive/sample.csv.gz");
    assert_eq!(r.mime_type, "application/gzip");
    assert_eq!(meta_text(&r, "inner_mime_type"), "text/csv");
    assert_eq!(meta_num(&r, "row_count"), 3);
}

// ---------------------------------------------------------------------------
// Images / audio
// ---------------------------------------------------------------------------

#[cfg(feature = "svg")]
#[test]
fn svg_fixture() {
    let r = extract("test_data/image/sample.svg");
    assert_eq!(r.mime_type, "image/svg+xml");
    assert!(text(&r).contains("fixture label"));
    assert_eq!(r.metadata.title(), Some("Sample SVG"));
    assert_eq!(meta_text(&r, "viewbox"), "0 0 200 100");
    assert_eq!(meta_num(&r, "element_rect_count"), 1);
    assert_eq!(meta_num(&r, "element_circle_count"), 1);
}

#[cfg(feature = "webp")]
#[test]
fn webp_fixture() {
    let r = extract("test_data/image/sample.webp");
    assert_eq!(r.mime_type, "image/webp");
    assert_eq!(meta_num(&r, "width"), 16);
    assert_eq!(meta_num(&r, "height"), 12);
}

#[cfg(feature = "mp3")]
#[test]
fn mp3_fixture() {
    let r = extract("test_data/audio/sample.mp3");
    assert_eq!(r.mime_type, "audio/mpeg");
    assert_eq!(meta_text(&r, "title"), "Sample Track");
    assert_eq!(meta_text(&r, "artist"), "Test Artist");
    assert_eq!(meta_text(&r, "album"), "Fixture Album");
    assert_eq!(meta_num(&r, "year"), 2024);
}
