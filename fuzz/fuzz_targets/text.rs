#![no_main]
//! Text formats: HTML, CSS, CSV, JSON, XML, Markdown, plain text, SVG.

use libfuzzer_sys::fuzz_target;
use omniparse::parsers::Parser;
use omniparse::parsers::image::SvgParser;
use omniparse::parsers::text::{
    CssParser, CsvParser, HtmlParser, JsonParser, MarkdownParser, PlainTextParser, XmlParser,
};

fuzz_target!(|data: &[u8]| {
    let parsers: &[&dyn Parser] = &[
        &HtmlParser,
        &CssParser,
        &CsvParser,
        &JsonParser,
        &XmlParser,
        &MarkdownParser,
        &PlainTextParser,
        &SvgParser,
    ];
    for parser in parsers {
        // Errors are fine; panics, hangs and runaway memory are what we hunt.
        let _ = parser.parse(data, parser.supported_types()[0]);
    }
});
