# Fuzzing omniparse

libFuzzer targets (via [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz))
for every parser. CI runs them weekly (`.github/workflows/fuzz.yml`).

| Target    | Parsers                                               |
| --------- | ----------------------------------------------------- |
| `ole2`    | DOC, PPT, XLS                                         |
| `ooxml`   | DOCX, XLSX, PPTX                                      |
| `odf`     | ODT, ODS, ODP, EPUB                                   |
| `pdf`     | PDF                                                   |
| `rtf`     | RTF                                                   |
| `text`    | HTML, CSS, CSV, JSON, XML, Markdown, plain text, SVG  |
| `image`   | PNG, JPEG, TIFF, WebP                                 |
| `archive` | ZIP, TAR, MP3                                         |
| `extract` | `extract_from_bytes`: detection + dispatch + parsing  |

## Running locally

Needs nightly Rust and cargo-fuzz:

```bash
rustup toolchain install nightly
cargo install cargo-fuzz --locked

fuzz/seed-corpus.sh                       # copy fixtures into fuzz/corpus/
cd fuzz
cargo +nightly fuzz run -O ole2 -- \
    -max_total_time=300 -rss_limit_mb=2048 -timeout=10 -max_len=1048576
```

The limits match CI: an input that panics, takes over 10 s, or makes the
process use over 2 GB is a finding. A tiny file that makes a parser allocate
without bound is a denial-of-service bug, not a test artefact.

## When a target finds something

The input is saved under `fuzz/artifacts/<target>/`. Reproduce it with
`cargo +nightly fuzz run -O <target> fuzz/artifacts/<target>/<file>`, then
add it (or a minimised copy, `cargo fuzz tmin`) as a regression test next to
the parser before fixing it.

`fuzz/` is its own Cargo workspace, so it does not affect the main crate's
lockfile, MSRV or `cargo-deny` checks.
