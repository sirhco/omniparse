#![no_main]
//! Office Open XML: DOCX, XLSX, PPTX.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::{DocxParser, PptxParser, XlsxParser};

fuzz_target!(|data: &[u8]| {
    let parsers: &[&dyn Parser] = &[&DocxParser, &XlsxParser, &PptxParser];
    for parser in parsers {
        // Errors are fine; panics, hangs and runaway memory are what we hunt.
        let _ = parser.parse(data, parser.supported_types()[0]);
    }
});
