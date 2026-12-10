#![no_main]
//! Legacy Excel (.xls), OLE2, via calamine.
//!
//! `XlsParser` runs calamine inside `catch_unwind` and reports a calamine
//! panic as `Error::CorruptedFile`, because calamine panics on some
//! malformed files (e.g. a truncated SST record, calamine 0.40). libFuzzer's
//! panic hook aborts on every panic, before that `catch_unwind` can act, so
//! this target installs a quiet hook that only records the message, and
//! aborts (printing it) only when a panic escapes the parser.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::document::XlsParser;
use std::panic;
use std::sync::{Mutex, Once};

static QUIET_HOOK: Once = Once::new();
static LAST_PANIC: Mutex<String> = Mutex::new(String::new());

fuzz_target!(|data: &[u8]| {
    QUIET_HOOK.call_once(|| {
        panic::set_hook(Box::new(|info| {
            *LAST_PANIC.lock().unwrap_or_else(|e| e.into_inner()) = info.to_string();
        }));
    });
    // Errors are fine; panics that escape the parser, hangs and runaway
    // memory are what we hunt.
    let parsed = panic::catch_unwind(|| XlsParser.parse(data, XlsParser.supported_types()[0]));
    if parsed.is_err() {
        let message = LAST_PANIC.lock().unwrap_or_else(|e| e.into_inner()).clone();
        eprintln!("panic escaped XlsParser: {message}");
        std::process::abort();
    }
});
