#![no_main]
//! Legacy PowerPoint (.ppt), OLE2.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::PptParser;

fuzz_target!(|data: &[u8]| {
    // Errors are fine; panics, hangs and runaway memory are what we hunt.
    let _ = PptParser.parse(data, PptParser.supported_types()[0]);
});
