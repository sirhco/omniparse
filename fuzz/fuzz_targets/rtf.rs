#![no_main]
//! RTF.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::text::RtfParser;

fuzz_target!(|data: &[u8]| {
    let parsers: &[&dyn Parser] = &[&RtfParser];
    for parser in parsers {
        // Errors are fine; panics, hangs and runaway memory are what we hunt.
        let _ = parser.parse(data, parser.supported_types()[0]);
    }
});
