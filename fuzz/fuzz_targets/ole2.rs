#![no_main]
//! Legacy OLE2 Office formats: DOC, PPT, XLS.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::{DocParser, PptParser, XlsParser};

fuzz_target!(|data: &[u8]| {
    let parsers: &[&dyn Parser] = &[&DocParser, &PptParser, &XlsParser];
    for parser in parsers {
        // Errors are fine; panics, hangs and runaway memory are what we hunt.
        let _ = parser.parse(data, parser.supported_types()[0]);
    }
});
