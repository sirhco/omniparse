#![no_main]
//! Outlook messages (.msg), OLE2.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::MsgParser;

fuzz_target!(|data: &[u8]| {
    // Errors are fine; panics, hangs and runaway memory are what we hunt.
    let _ = MsgParser.parse(data, MsgParser.supported_types()[0]);
});
