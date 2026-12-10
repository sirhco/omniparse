#![no_main]
//! Archives (ZIP, TAR) and MP3 tags.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::archive::{TarParser, ZipParser};
use omniparse::parsers::audio::Mp3Parser;

fuzz_target!(|data: &[u8]| {
    let parsers: &[&dyn Parser] = &[&ZipParser, &TarParser, &Mp3Parser];
    for parser in parsers {
        // Errors are fine; panics, hangs and runaway memory are what we hunt.
        let _ = parser.parse(data, parser.supported_types()[0]);
    }
});
