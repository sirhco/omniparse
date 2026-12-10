#![no_main]
//! Raster images: PNG, JPEG, TIFF, WebP.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::image::{JpegParser, PngParser, TiffParser, WebpParser};

fuzz_target!(|data: &[u8]| {
    let parsers: &[&dyn Parser] = &[&PngParser, &JpegParser, &TiffParser, &WebpParser];
    for parser in parsers {
        // Errors are fine; panics, hangs and runaway memory are what we hunt.
        let _ = parser.parse(data, parser.supported_types()[0]);
    }
});
