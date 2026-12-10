#![no_main]
//! The whole pipeline on arbitrary bytes: detection, dispatch, parsing.

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = omniparse::extract_from_bytes(data, None);
});
