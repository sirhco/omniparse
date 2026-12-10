#![no_main]
//! Email messages (.eml): MIME parsing via mailparse.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::EmlParser;

fuzz_target!(|data: &[u8]| {
    // Errors are fine; panics, hangs and runaway memory are what we hunt.
    let _ = EmlParser.parse(data, EmlParser.supported_types()[0]);
});
