//! Unit tests for type detection functionality

use omniparse::core::Content;
use omniparse::detection::{DetectionMethod, Detector, TypeDetector};
use omniparse::extract_from_path;
use std::io::Write;
use std::path::Path;

#[test]
fn test_magic_bytes_pdf_detection() {
    let detector = TypeDetector::new();
    let pdf_data = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3";

    let result = detector.detect_from_bytes(pdf_data);

    assert_eq!(result.mime_type, "application/pdf");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
    assert!(
        result.confidence >= 0.9,
        "Magic bytes should have high confidence"
    );
}

#[test]
fn test_magic_bytes_png_detection() {
    let detector = TypeDetector::new();
    let png_data = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";

    let result = detector.detect_from_bytes(png_data);

    assert_eq!(result.mime_type, "image/png");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
    assert!(result.confidence >= 0.9);
}

#[test]
fn test_magic_bytes_jpeg_detection() {
    let detector = TypeDetector::new();
    let jpeg_data = b"\xFF\xD8\xFF\xE0\x00\x10JFIF";

    let result = detector.detect_from_bytes(jpeg_data);

    assert_eq!(result.mime_type, "image/jpeg");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
    assert!(result.confidence >= 0.9);
}

#[test]
fn test_magic_bytes_zip_detection() {
    let detector = TypeDetector::new();
    let zip_data = b"PK\x03\x04\x14\x00\x00\x00";

    let result = detector.detect_from_bytes(zip_data);

    // A ZIP signature with no recognisable document inside is a plain archive.
    assert_eq!(result.mime_type, "application/zip");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
    assert!(result.confidence >= 0.9);
}

#[test]
fn test_magic_bytes_gzip_detection() {
    let detector = TypeDetector::new();
    let gzip_data = b"\x1F\x8B\x08\x00\x00\x00\x00\x00";

    let result = detector.detect_from_bytes(gzip_data);

    assert_eq!(result.mime_type, "application/gzip");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
    assert!(result.confidence >= 0.9);
}

#[test]
fn test_content_analysis_json_detection() {
    let detector = TypeDetector::new();
    let json_data = b"{\"key\": \"value\", \"number\": 42}";

    let result = detector.detect_from_bytes(json_data);

    assert_eq!(result.mime_type, "application/json");
    // JSON starting with { has magic bytes pattern, so it's detected as MagicBytes
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
    assert!(result.confidence >= 0.9);
}

#[test]
fn test_content_analysis_json_array_detection() {
    let detector = TypeDetector::new();
    let json_data = b"[1, 2, 3, 4, 5]";

    let result = detector.detect_from_bytes(json_data);

    assert_eq!(result.mime_type, "application/json");
    // JSON starting with [ has magic bytes pattern, so it's detected as MagicBytes
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_content_analysis_xml_detection() {
    let detector = TypeDetector::new();
    let xml_data = b"<?xml version=\"1.0\"?><root><element>text</element></root>";

    let result = detector.detect_from_bytes(xml_data);

    // XML starting with <?xml has magic bytes pattern
    assert!(result.mime_type == "text/xml" || result.mime_type == "image/svg+xml");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
    assert!(result.confidence >= 0.9);
}

#[test]
fn test_content_analysis_html_detection() {
    let detector = TypeDetector::new();
    let html_data = b"<html><head><title>Test</title></head><body>Content</body></html>";

    let result = detector.detect_from_bytes(html_data);

    assert_eq!(result.mime_type, "text/html");
    // HTML starting with <html has magic bytes pattern
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_content_analysis_csv_detection() {
    let detector = TypeDetector::new();
    let csv_data = b"name,age,city\nJohn,30,NYC\nJane,25,LA";

    let result = detector.detect_from_bytes(csv_data);

    assert_eq!(result.mime_type, "text/csv");
    assert_eq!(result.detected_by, DetectionMethod::ContentAnalysis);
}

/// Prose whose first line happens to contain a comma is not CSV: the
/// following lines don't have a matching number of fields.
#[test]
fn test_prose_with_comma_in_first_line_is_plain_text() {
    let detector = TypeDetector::new();
    let text = b"Hello, World!\nThis is a sample plain text file for testing.\nIt contains multiple lines.\n";
    assert_eq!(detector.detect_from_bytes(text).mime_type, "text/plain");
}

#[test]
fn test_csv_detection_requires_consistent_field_counts() {
    let detector = TypeDetector::new();
    let ragged = b"a,b,c\n1,2\n3,4,5,6\n";
    assert_eq!(detector.detect_from_bytes(ragged).mime_type, "text/plain");
}

#[test]
fn test_csv_detection_handles_quoted_commas_and_tabs() {
    let detector = TypeDetector::new();
    let quoted = b"name,address\n\"Smith, J\",\"1 Main St, Springfield\"\nDoe,Elm\n";
    assert_eq!(detector.detect_from_bytes(quoted).mime_type, "text/csv");
    let tsv = b"name\tage\nAlice\t30\nBob\t25\n";
    assert_eq!(detector.detect_from_bytes(tsv).mime_type, "text/csv");
}

/// Path detection only samples the first 8 KB, which can cut the last row
/// short. That partial row must not disqualify an otherwise valid CSV.
#[test]
fn test_large_csv_with_truncated_sample_is_still_csv() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.dat");
    let mut body = String::from("id,name,score\n");
    for i in 0..2000 {
        body.push_str(&format!("{i},user{i},{}\n", i * 7));
    }
    assert!(body.len() > 8192);
    std::fs::write(&path, body).unwrap();
    assert_eq!(detector_mime(&path), "text/csv");
}

fn detector_mime(path: &std::path::Path) -> String {
    TypeDetector::new()
        .detect_from_path(path)
        .unwrap()
        .mime_type
}

#[test]
fn test_content_analysis_plain_text_detection() {
    let detector = TypeDetector::new();
    let text_data = b"This is just plain text without any special formatting.";

    let result = detector.detect_from_bytes(text_data);

    assert_eq!(result.mime_type, "text/plain");
    assert_eq!(result.detected_by, DetectionMethod::ContentAnalysis);
}

#[test]
fn test_extension_fallback_pdf() {
    let detector = TypeDetector::new();
    // Binary data that doesn't match any magic bytes but is valid UTF-8
    // Use non-UTF-8 bytes to avoid content analysis detecting it as text
    let unknown_data = b"\xFF\xFE\x00\x01\x02\x03\x04\x05";

    let result = detector.detect(unknown_data, Some("document.pdf"));

    assert_eq!(result.mime_type, "application/pdf");
    assert_eq!(result.detected_by, DetectionMethod::Extension);
    assert!(result.confidence >= 0.3 && result.confidence <= 0.5);
}

#[test]
fn test_extension_fallback_docx() {
    let detector = TypeDetector::new();
    let unknown_data = b"\xFF\xFE\x00\x01\x02\x03\x04\x05";

    let result = detector.detect(unknown_data, Some("report.docx"));

    assert_eq!(
        result.mime_type,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    );
    assert_eq!(result.detected_by, DetectionMethod::Extension);
}

#[test]
fn test_extension_fallback_jpeg() {
    let detector = TypeDetector::new();
    let unknown_data = b"\xFF\xFE\x00\x01\x02\x03\x04\x05";

    let result = detector.detect(unknown_data, Some("photo.jpg"));

    assert_eq!(result.mime_type, "image/jpeg");
    assert_eq!(result.detected_by, DetectionMethod::Extension);
}

#[test]
fn test_extension_fallback_case_insensitive() {
    let detector = TypeDetector::new();
    let unknown_data = b"\xFF\xFE\x00\x01\x02\x03\x04\x05";

    let result = detector.detect(unknown_data, Some("FILE.PDF"));

    assert_eq!(result.mime_type, "application/pdf");
    assert_eq!(result.detected_by, DetectionMethod::Extension);
}

#[test]
fn test_unknown_file_type_no_magic_no_extension() {
    let detector = TypeDetector::new();
    // Use non-UTF-8 bytes to avoid being detected as text
    let unknown_data = b"\xFF\xFE\xFD\xFC\xFB\xFA\xF9\xF8\xF7\xF6";

    let result = detector.detect_from_bytes(unknown_data);

    assert_eq!(result.mime_type, "application/octet-stream");
    assert_eq!(result.detected_by, DetectionMethod::Unknown);
    assert!(
        result.confidence < 0.2,
        "Unknown type should have very low confidence"
    );
}

#[test]
fn test_unknown_file_type_with_unsupported_extension() {
    let detector = TypeDetector::new();
    let unknown_data = b"\xFF\xFE\xFD\xFC\xFB\xFA";

    let result = detector.detect(unknown_data, Some("file.xyz"));

    assert_eq!(result.mime_type, "application/octet-stream");
    assert_eq!(result.detected_by, DetectionMethod::Unknown);
}

#[test]
fn test_empty_file_detection() {
    let detector = TypeDetector::new();
    let empty_data = b"";

    let result = detector.detect_from_bytes(empty_data);

    assert_eq!(result.mime_type, "application/octet-stream");
    assert_eq!(result.detected_by, DetectionMethod::Unknown);
}

#[test]
fn test_confidence_scoring_magic_bytes() {
    let detector = TypeDetector::new();
    let pdf_data = b"%PDF-1.7";

    let result = detector.detect_from_bytes(pdf_data);

    assert!(
        result.confidence >= 0.9 && result.confidence <= 1.0,
        "Magic bytes detection should have 0.9-1.0 confidence, got {}",
        result.confidence
    );
}

#[test]
fn test_confidence_scoring_content_analysis() {
    let detector = TypeDetector::new();
    // Use plain text that will be detected via content analysis, not magic bytes
    let text_data = b"This is some plain text without special formatting or structure.";

    let result = detector.detect_from_bytes(text_data);

    assert_eq!(result.detected_by, DetectionMethod::ContentAnalysis);
    assert!(
        result.confidence >= 0.6 && result.confidence <= 0.8,
        "Content analysis should have 0.6-0.8 confidence, got {}",
        result.confidence
    );
}

#[test]
fn test_confidence_scoring_extension() {
    let detector = TypeDetector::new();
    let unknown_data = b"\xFF\xFE\xFD\xFC";

    let result = detector.detect(unknown_data, Some("test.txt"));

    assert_eq!(result.detected_by, DetectionMethod::Extension);
    assert!(
        result.confidence >= 0.3 && result.confidence <= 0.5,
        "Extension detection should have 0.3-0.5 confidence, got {}",
        result.confidence
    );
}

#[test]
fn test_magic_bytes_priority_over_content_analysis() {
    let detector = TypeDetector::new();
    // PDF magic bytes at start, but also looks like text
    let pdf_data = b"%PDF-1.4\nSome text content";

    let result = detector.detect_from_bytes(pdf_data);

    assert_eq!(result.mime_type, "application/pdf");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_content_analysis_priority_over_extension() {
    let detector = TypeDetector::new();
    // JSON content but wrong extension
    let json_data = b"{\"key\": \"value\"}";

    let result = detector.detect(json_data, Some("file.txt"));

    assert_eq!(result.mime_type, "application/json");
    // JSON has magic bytes pattern, so it's detected as MagicBytes (which has higher priority)
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_detect_from_path_with_real_file() {
    let detector = TypeDetector::new();

    // Test with an actual test file
    let result = detector.detect_from_path(Path::new("test_data/document/sample.pdf"));

    assert!(result.is_ok());
    let result = result.unwrap();
    assert_eq!(result.mime_type, "application/pdf");
}

#[test]
fn test_tar_magic_bytes_with_offset() {
    let detector = TypeDetector::new();
    // TAR has magic bytes at offset 257
    let mut tar_data = vec![0u8; 262];
    tar_data[257..262].copy_from_slice(b"ustar");

    let result = detector.detect_from_bytes(&tar_data);

    assert_eq!(result.mime_type, "application/x-tar");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_svg_xml_detection() {
    let detector = TypeDetector::new();
    let svg_data = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"50\"/></svg>";

    let result = detector.detect_from_bytes(svg_data);

    assert_eq!(result.mime_type, "image/svg+xml");
    // SVG starting with <svg has magic bytes pattern
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_multiple_zip_based_formats() {
    let detector = TypeDetector::new();
    let zip_signature = b"PK\x03\x04";

    // All these formats share the ZIP signature
    // Detection should succeed but may not distinguish between them without deeper analysis
    let result = detector.detect_from_bytes(zip_signature);

    // Should detect as some ZIP-based format
    assert!(
        result.mime_type.contains("zip")
            || result.mime_type.contains("openxmlformats")
            || result.mime_type.contains("oasis")
    );
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_tiff_little_endian() {
    let detector = TypeDetector::new();
    let tiff_data = b"\x49\x49\x2A\x00";

    let result = detector.detect_from_bytes(tiff_data);

    assert_eq!(result.mime_type, "image/tiff");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_tiff_big_endian() {
    let detector = TypeDetector::new();
    let tiff_data = b"\x4D\x4D\x00\x2A";

    let result = detector.detect_from_bytes(tiff_data);

    assert_eq!(result.mime_type, "image/tiff");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_detector_trait_implementation() {
    let detector = TypeDetector::new();
    let pdf_data = b"%PDF-1.5";

    // Test using the Detector trait
    let result = detector.detect(pdf_data, None);

    assert_eq!(result.mime_type, "application/pdf");
    assert_eq!(result.detected_by, DetectionMethod::MagicBytes);
}

#[test]
fn test_detector_trait_with_filename() {
    let detector = TypeDetector::new();
    let unknown_data = b"\xFF\xFE\xFD\xFC";

    // Test using the Detector trait with filename
    let result = detector.detect(unknown_data, Some("document.pdf"));

    assert_eq!(result.mime_type, "application/pdf");
    assert_eq!(result.detected_by, DetectionMethod::Extension);
}

const DOCX_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// Build an in-memory ZIP with the given entries.
fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        for (name, data) in entries {
            w.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn plain_zip_is_application_zip_by_bytes_path_and_filename() {
    let data = zip_with(&[("a.txt", b"alpha"), ("b.txt", b"beta")]);
    let detector = TypeDetector::new();
    assert_eq!(
        detector.detect_from_bytes(&data).mime_type,
        "application/zip"
    );
    assert_eq!(
        detector.detect(&data, Some("archive.zip")).mime_type,
        "application/zip"
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive.zip");
    std::fs::write(&path, &data).unwrap();
    assert_eq!(
        detector.detect_from_path(&path).unwrap().mime_type,
        "application/zip"
    );
    let bare = dir.path().join("archive");
    std::fs::write(&bare, &data).unwrap();
    assert_eq!(
        detector.detect_from_path(&bare).unwrap().mime_type,
        "application/zip"
    );
}

#[test]
fn non_openxml_zip_named_docx_is_routed_by_extension() {
    let data = zip_with(&[("notes.txt", b"not a document")]);
    let detector = TypeDetector::new();

    let r = detector.detect(&data, Some("report.docx"));
    assert_eq!(r.mime_type, DOCX_MIME);
    assert_eq!(r.detected_by, DetectionMethod::Extension);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.docx");
    std::fs::write(&path, &data).unwrap();
    let r = detector.detect_from_path(&path).unwrap();
    assert_eq!(r.mime_type, DOCX_MIME);
    assert_eq!(r.detected_by, DetectionMethod::Extension);

    // No filename: nothing to go on but the content.
    assert_eq!(
        detector.detect_from_bytes(&data).mime_type,
        "application/zip"
    );
}

#[test]
fn real_docx_fixture_still_detected_by_content() {
    let r = TypeDetector::new()
        .detect_from_path(Path::new("test_data/document/sample.docx"))
        .unwrap();
    assert_eq!(r.mime_type, DOCX_MIME);
    assert_eq!(r.detected_by, DetectionMethod::MagicBytes);
}

/// Copy a ZIP-based fixture and append a stored 20 KB entry so the file is
/// larger than the 8 KB sample `detect_from_path` reads.
fn padded_copy(src: &str, dest: &Path) {
    std::fs::copy(src, dest).unwrap();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dest)
        .unwrap();
    let mut w = zip::ZipWriter::new_append(file).unwrap();
    w.start_file(
        "pad.bin",
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .unwrap();
    w.write_all(&vec![0xA5u8; 20 * 1024]).unwrap();
    w.finish().unwrap();
    assert!(std::fs::metadata(dest).unwrap().len() > 8192);
}

#[test]
fn large_zip_containers_detected_by_content() {
    let cases = [
        ("test_data/document/sample.docx", "docx", DOCX_MIME),
        (
            "test_data/document/sample.xlsx",
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
        (
            "test_data/document/sample.pptx",
            "pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (
            "test_data/document/sample.odt",
            "odt",
            "application/vnd.oasis.opendocument.text",
        ),
        (
            "test_data/document/sample.epub",
            "epub",
            "application/epub+zip",
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    let detector = TypeDetector::new();
    for (src, ext, mime) in cases {
        for name in [format!("big.{ext}"), format!("big_{ext}_noext")] {
            let path = dir.path().join(&name);
            padded_copy(src, &path);
            let r = detector.detect_from_path(&path).unwrap();
            assert_eq!(r.mime_type, mime, "{name}");
            assert_eq!(r.detected_by, DetectionMethod::MagicBytes, "{name}");
            assert!(
                (r.confidence - 0.95).abs() < f32::EPSILON,
                "{name}: {}",
                r.confidence
            );
        }
    }
}

#[test]
fn large_xlsx_extracts_by_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.xlsx");
    padded_copy("test_data/document/sample.xlsx", &path);
    let r = extract_from_path(&path).expect("a 20 KB+ XLSX must extract");
    assert_eq!(
        r.mime_type,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    match &r.content {
        Content::Text(t) => assert!(t.contains("Laptop,5,999.99"), "{t}"),
        other => panic!("expected text, got {other:?}"),
    }
}

/// Path detection (whole-file OLE2 directory) and byte detection must agree on
/// the subtype of every committed legacy Office fixture.
#[test]
fn test_ole2_fixtures_path_and_bytes_detection_agree() {
    let detector = TypeDetector::new();
    for (name, expected) in [
        ("sample.doc", "application/msword"),
        ("sample.xls", "application/vnd.ms-excel"),
        ("sample.ppt", "application/vnd.ms-powerpoint"),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("test_data/document")
            .join(name);
        let by_path = detector.detect_from_path(&path).expect("detect from path");
        let bytes = std::fs::read(&path).expect("read fixture");
        let by_bytes = detector.detect_from_bytes(&bytes);
        assert_eq!(by_path.mime_type, expected, "{name} by path");
        assert_eq!(by_bytes.mime_type, expected, "{name} by bytes");
        assert_eq!(by_path.detected_by, DetectionMethod::MagicBytes, "{name}");
    }
}

#[test]
fn test_email_detected_from_its_header_block() {
    let detector = TypeDetector::new();
    let detect = |data: &[u8]| detector.detect_from_bytes(data).mime_type;

    let email = b"Return-Path: <a@example.com>\r\n\
        Received: from mx.example.com\r\n\tby mail.example.org; Tue, 1 Dec 2026 10:00:00 +0000\r\n\
        From: Alice <a@example.com>\r\nTo: b@example.com\r\nSubject: Hi\r\n\r\nBody\r\n";
    assert_eq!(detect(email), "message/rfc822");

    // The body may be 8-bit text that isn't UTF-8.
    let latin1 = b"From: a@example.com\nTo: b@example.com\nDate: Tue, 1 Dec 2026 10:00:00 +0000\n\nCaf\xe9\n";
    assert_eq!(detect(latin1), "message/rfc822");

    // A header block longer than the detection sample still counts.
    let mut long = b"From: a@example.com\nSubject: Hi\nMessage-ID: <x@example.com>\n".to_vec();
    while long.len() < 9000 {
        long.extend_from_slice(b"X-Filler: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n");
    }
    assert_eq!(detect(&long[..8192]), "message/rfc822");
}

#[test]
fn test_text_with_colons_is_not_email() {
    let detector = TypeDetector::new();
    let detect = |data: &[u8]| detector.detect_from_bytes(data).mime_type;
    for text in [
        // Front matter: the first line is not a field.
        &b"---\ntitle: Notes\nauthor: Me\ndate: 2026-12-01\n---\n\nText\n"[..],
        // Fields, but none of From/Received.
        b"Title: Notes\nAuthor: Me\nDate: 2026-12-01\n\nText\n",
        // A From line followed by prose.
        b"From: Alice\nthis is a note, not a header\n\nText\n",
        // Too few fields.
        b"From: Alice\nSubject: Hi\n\nText\n",
        // Not terminated by a blank line and not truncated.
        b"From: a@example.com\nTo: b@example.com\nSubject: Hi\n",
    ] {
        assert_ne!(
            detect(text),
            "message/rfc822",
            "{}",
            String::from_utf8_lossy(text)
        );
    }
}

#[test]
fn test_email_with_mbox_envelope_line_is_detected() {
    let detector = TypeDetector::new();
    let data = b"From alice@example.com Tue Dec  1 10:00:00 2026\n\
        Received: from mx.example.com\nFrom: alice@example.com\nTo: bob@example.com\n\
        Subject: Saved by mutt\n\nHello\n";
    assert_eq!(detector.detect_from_bytes(data).mime_type, "message/rfc822");
}
