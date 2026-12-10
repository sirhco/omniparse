# Fuzzing omniparse

libFuzzer targets (via [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz))
for every parser. CI runs them weekly (`.github/workflows/fuzz.yml`).

| Target    | Parsers                                               |
| --------- | ----------------------------------------------------- |
| `doc`     | Legacy Word (.doc)                                    |
| `ppt`     | Legacy PowerPoint (.ppt)                              |
| `msg`     | Outlook messages (.msg)                               |
| `eml`     | Email messages (.eml)                                 |
| `xls`     | Legacy Excel (.xls), via calamine                     |
| `ooxml`   | DOCX, XLSX, PPTX                                      |
| `odf`     | ODT, ODS, ODP, EPUB                                   |
| `pdf`     | PDF                                                   |
| `rtf`     | RTF                                                   |
| `text`    | HTML, CSS, CSV, JSON, XML, Markdown, plain text, SVG  |
| `image`   | PNG, JPEG, TIFF, WebP                                 |
| `archive` | ZIP, TAR, gzip, MP3                                   |
| `extract` | `extract_from_bytes`: detection + dispatch + parsing  |

## Running locally

Needs nightly Rust and cargo-fuzz:

```bash
rustup toolchain install nightly
cargo install cargo-fuzz --locked

fuzz/seed-corpus.sh                       # copy fixtures into fuzz/corpus/
cd fuzz
cargo +nightly fuzz run -O doc -- \
    -max_total_time=300 -rss_limit_mb=2048 -timeout=10 -max_len=1048576
```

The limits match CI: an input that panics, takes over 10 s, or makes the
process use over 2 GB is a finding. A tiny file that makes a parser allocate
without bound is a denial-of-service bug, not a test artefact.

## Seeds

`fuzz/seed-corpus.sh` copies the matching `test_data/` fixtures into each
target's corpus, except for `ppt`. Of `test_data/document/sample.ppt`'s
462 KB, 442 KB is a thumbnail inside its `SummaryInformation` stream, which
the slide parser never reads, so the target crawled (about 120 inputs a
second). `fuzz/seeds/ppt/sample-small.ppt` is the same file with the
`Current User`, `PowerPoint Document` and `DocumentSummaryInformation`
streams copied as-is and `SummaryInformation` taken from
`test_data/document/sample.doc` (any OLE2 summary stream has the same
format). It parses to the same slides and runs about 11 times faster.

## Contained panics (`xls`)

`XlsParser` runs calamine inside `catch_unwind` and reports its panics as
`CorruptedFile`, since calamine 0.40 panics on some malformed files (a
truncated SST record, for one). libFuzzer aborts on any panic before that
`catch_unwind` acts, so the `xls` target swaps in a quiet panic hook and
aborts, printing the message, only when a panic escapes the parser.

## When a target finds something

The input is saved under `fuzz/artifacts/<target>/`. Reproduce it with
`cargo +nightly fuzz run -O <target> fuzz/artifacts/<target>/<file>`, then
add it (or a minimised copy, `cargo fuzz tmin`) as a regression test next to
the parser before fixing it.

`fuzz/` is its own Cargo workspace, so it does not affect the main crate's
lockfile, MSRV or `cargo-deny` checks.
