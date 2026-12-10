//! Small inputs must not make a parser allocate hundreds of MB.
//!
//! Both cases were found by fuzz targets:
//! - `image`: a 3.6 KB JPEG whose header claims 65065 x 2439 pixels made the
//!   parser decode ~476 MB of pixels it then threw away.
//! - `xls`: a 6.6 KB XLS with one cell at row 63232, column 253 made calamine
//!   build a ~16 million cell grid (~514 MB), which the parser then copied.
//! - XLSX, by the same mechanism: a 1.5 KB file with cells at A1 and XFD1000
//!   asks calamine for a ~16 million cell grid when a sheet is read.
//! - ZIP-based documents (DOCX, PPTX, XLSX, ODF, EPUB): a 286 KB DOCX whose
//!   document.xml deflates from 280 MiB of text (a "zip bomb") was read into
//!   memory in full. Type detection had the same problem with a bomb in
//!   `[Content_Types].xml`, which it reads to tell DOCX, XLSX and PPTX apart.
//! - PDF: a 286 KB PDF whose FlateDecode content stream inflates to 280 MiB
//!   was inflated in full to extract its text.
//! - gzip: a 280 KB file of 280 MiB of zeros must be refused before it is
//!   decompressed.
//! - OCR, with the `image` JPEG: OCR decodes the pixels, so it must refuse an
//!   image that large before decoding (`ocr` feature).
//!
//! A counting allocator measures each parse's peak heap use. (Own test
//! binary: the global allocator applies to everything in it.)

use omniparse::MetadataValue;
use omniparse::parsers::Parser;
use omniparse::parsers::document::{
    DocxParser, OdpParser, OdsParser, OdtParser, PptxParser, XlsParser, XlsxParser,
};
use omniparse::parsers::image::{JpegParser, PngParser, TiffParser};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = CURRENT.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) };
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// Tests share the counters, so they take turns.
static SERIAL: Mutex<()> = Mutex::new(());

/// Peak heap growth, in bytes, while running `f`.
fn peak_during<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = CURRENT.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let out = f();
    (out, PEAK.load(Ordering::Relaxed) - base)
}

const LIMIT: usize = 16 * 1024 * 1024;

#[test]
fn jpeg_with_huge_dimensions_reads_header_only() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/image/huge_dimensions.jpg").unwrap();
    let (result, peak) = peak_during(|| JpegParser.parse(&data, "image/jpeg"));
    let result = result.unwrap();
    assert_eq!(
        result.metadata.get("width"),
        Some(&MetadataValue::Number(65065))
    );
    assert_eq!(
        result.metadata.get("height"),
        Some(&MetadataValue::Number(2439))
    );
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

#[test]
fn sample_images_parse_within_memory_limit() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg_attr(not(feature = "webp"), allow(unused_mut))]
    let mut cases: Vec<(&dyn Parser, &str, &str)> = vec![
        (&PngParser, "test_data/image/sample.png", "image/png"),
        (&JpegParser, "test_data/ocr/hello_world.jpg", "image/jpeg"),
        (&TiffParser, "test_data/image/sample.tiff", "image/tiff"),
    ];
    #[cfg(feature = "webp")]
    cases.push((
        &omniparse::parsers::image::WebpParser,
        "test_data/image/sample.webp",
        "image/webp",
    ));
    for (parser, path, mime) in cases {
        let data = std::fs::read(path).unwrap();
        let (result, peak) = peak_during(|| parser.parse(&data, mime));
        let result = result.unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(result.metadata.get("width").is_some(), "{path}");
        assert!(
            peak < LIMIT,
            "{path}: peak heap {} MB",
            peak / (1024 * 1024)
        );
    }
}

#[test]
fn xls_with_huge_cell_range_is_rejected_before_allocating() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/document/huge_range.xls").unwrap();
    let (result, peak) = peak_during(|| XlsParser.parse(&data, "application/vnd.ms-excel"));
    let Err(err) = result else {
        panic!("a ~16 million cell workbook should be refused, but parsed");
    };
    assert!(err.to_string().contains("cell limit"), "{err}");
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

#[test]
fn sample_xls_parses_within_memory_limit() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/document/sample.xls").unwrap();
    let (result, peak) = peak_during(|| XlsParser.parse(&data, "application/vnd.ms-excel"));
    let result = result.unwrap();
    assert_eq!(
        result.metadata.get("sheet_count"),
        Some(&MetadataValue::Number(2))
    );
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

#[test]
fn xlsx_with_huge_cell_range_is_rejected_before_allocating() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/document/huge_range.xlsx").unwrap();
    let (result, peak) = peak_during(|| XlsxParser.parse(&data, XLSX_MIME));
    let Err(err) = result else {
        panic!("a ~16 million cell workbook should be refused, but parsed");
    };
    assert!(err.to_string().contains("cell limit"), "{err}");
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

#[test]
fn sample_xlsx_parses_within_memory_limit() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/document/sample.xlsx").unwrap();
    let (result, peak) = peak_during(|| XlsxParser.parse(&data, XLSX_MIME));
    let result = result.unwrap();
    assert!(result.metadata.get("sheet_count").is_some());
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

/// Every ZIP-based parser must refuse the bomb before inflating it:
/// `check_zip_bomb` reads only the sizes in the ZIP's central directory.
#[test]
fn zip_bomb_is_rejected_before_inflating() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/document/zip_bomb.docx").unwrap();
    #[cfg_attr(not(feature = "epub"), allow(unused_mut))]
    let mut parsers: Vec<(&dyn Parser, &str)> = vec![
        (
            &DocxParser,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        (
            &PptxParser,
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (&XlsxParser, XLSX_MIME),
        (&OdtParser, "application/vnd.oasis.opendocument.text"),
        (&OdsParser, "application/vnd.oasis.opendocument.spreadsheet"),
        (
            &OdpParser,
            "application/vnd.oasis.opendocument.presentation",
        ),
    ];
    #[cfg(feature = "epub")]
    parsers.push((
        &omniparse::parsers::document::EpubParser,
        "application/epub+zip",
    ));
    for (parser, mime) in parsers {
        let (result, peak) = peak_during(|| parser.parse(&data, mime));
        let Err(err) = result else {
            panic!(
                "{}: a 280 MiB zip bomb should be refused, but parsed",
                parser.name()
            );
        };
        assert!(
            err.to_string().contains("ZIP bomb"),
            "{}: {err}",
            parser.name()
        );
        assert!(
            peak < LIMIT,
            "{}: peak heap {} MB",
            parser.name(),
            peak / (1024 * 1024)
        );
    }
}

/// Detection runs before any parser, so it must not inflate a bomb either.
#[test]
fn detection_reads_a_bounded_prefix_of_content_types() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/document/zip_bomb_content_types.docx").unwrap();
    let detector = omniparse::detection::TypeDetector::new();
    let (detection, peak) = peak_during(|| detector.detect_from_bytes(&data));
    assert_eq!(
        detection.mime_type,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    );
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

#[test]
fn sample_zip_documents_parse_within_memory_limit() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let cases: [(&dyn Parser, &str, &str); 3] = [
        (
            &DocxParser,
            "test_data/document/sample.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        (
            &PptxParser,
            "test_data/document/sample.pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (
            &OdtParser,
            "test_data/document/sample.odt",
            "application/vnd.oasis.opendocument.text",
        ),
    ];
    for (parser, path, mime) in cases {
        let data = std::fs::read(path).unwrap();
        let (result, peak) = peak_during(|| parser.parse(&data, mime));
        result.unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            peak < LIMIT,
            "{path}: peak heap {} MB",
            peak / (1024 * 1024)
        );
    }
}

/// A PDF must be refused before any tier (lopdf, raw scan, pdf-extract)
/// inflates its streams.
#[cfg(feature = "pdf")]
#[test]
fn pdf_bomb_is_rejected_before_inflating() {
    use omniparse::parsers::document::PdfParser;
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/document/pdf_bomb.pdf").unwrap();
    let (result, peak) = peak_during(|| PdfParser.parse(&data, "application/pdf"));
    let Err(err) = result else {
        panic!("a PDF inflating to 280 MiB should be refused, but parsed");
    };
    assert!(err.to_string().contains("inflate limit"), "{err}");
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

#[cfg(feature = "pdf")]
#[test]
fn sample_pdfs_parse_within_memory_limit() {
    use omniparse::parsers::document::PdfParser;
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for path in ["test_data/document/sample.pdf", "test_data/ocr/scanned.pdf"] {
        let data = std::fs::read(path).unwrap();
        let (result, peak) = peak_during(|| PdfParser.parse(&data, "application/pdf"));
        result.unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            peak < LIMIT,
            "{path}: peak heap {} MB",
            peak / (1024 * 1024)
        );
    }
}

#[test]
fn gzip_bomb_is_rejected_before_decompressing() {
    use omniparse::parsers::archive::GzipParser;
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/archive/gzip_bomb.gz").unwrap();
    let (result, peak) = peak_during(|| GzipParser.parse(&data, "application/gzip"));
    let Err(err) = result else {
        panic!("a gzip file inflating to 280 MiB should be refused, but parsed");
    };
    assert!(err.to_string().contains("inflate limit"), "{err}");
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}

/// OCR decodes pixels (metadata doesn't), so it must check the header's
/// size first. `OMNIPARSE_OCR` is read on each call; the SERIAL lock keeps
/// other tests from seeing it set.
#[cfg(feature = "ocr")]
#[test]
fn ocr_refuses_huge_image_before_decoding() {
    use omniparse::ocr::{OcrAttempt, run_ocr};
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let data = std::fs::read("test_data/image/huge_dimensions.jpg").unwrap();
    // SAFETY: tests in this binary take SERIAL before touching the
    // environment or parsing, so nothing reads it concurrently.
    unsafe { std::env::set_var("OMNIPARSE_OCR", "classical") };
    let (attempt, peak) = peak_during(|| run_ocr(&data));
    unsafe { std::env::remove_var("OMNIPARSE_OCR") };
    match attempt {
        OcrAttempt::Error(message) => assert!(message.contains("pixel limit"), "{message}"),
        other => panic!("expected a size error, got {other:?}"),
    }
    assert!(peak < LIMIT, "peak heap {} MB", peak / (1024 * 1024));
}
