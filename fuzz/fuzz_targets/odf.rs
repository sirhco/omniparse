#![no_main]
//! OpenDocument (ODT, ODS, ODP) and EPUB.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::{EpubParser, OdpParser, OdsParser, OdtParser};

fuzz_target!(|data: &[u8]| {
    let parsers: &[&dyn Parser] = &[&OdtParser, &OdsParser, &OdpParser, &EpubParser];
    for parser in parsers {
        // Errors are fine; panics, hangs and runaway memory are what we hunt.
        let _ = parser.parse(data, parser.supported_types()[0]);
    }
});
