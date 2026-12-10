#![no_main]
//! Legacy Excel (.xls), OLE2, via calamine.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::XlsParser;

fuzz_target!(|data: &[u8]| {
    // Errors are fine; panics, hangs and runaway memory are what we hunt.
    let _ = XlsParser.parse(data, XlsParser.supported_types()[0]);
});
