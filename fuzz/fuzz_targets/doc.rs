#![no_main]
//! Legacy Word (.doc), OLE2.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::DocParser;

fuzz_target!(|data: &[u8]| {
    // Errors are fine; panics, hangs and runaway memory are what we hunt.
    let _ = DocParser.parse(data, DocParser.supported_types()[0]);
});
