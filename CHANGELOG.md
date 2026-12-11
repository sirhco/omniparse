# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.8] - 2026-12-11

### Added
- Outlook MSG: a message whose only body is compressed RTF (`PidTagRtfCompressed`, as some Outlook versions save it) now has its body extracted, with `body_format` `rtf`. Before, it gave the header block with no body. The plain-text and HTML bodies still come first when present. New fixture: `test_data/document/sample_rtf_body.msg`.

### Fixed
- RTF: `\'XX` bytes were decoded as Latin-1 whatever the document declared, so Windows-1252 punctuation such as `\'92` (’) became invisible control characters, and Big5 or Shift_JIS text became Latin-1 garbage. They are now decoded in the document's `\ansicpg` code page (Windows-1252 when absent). `\uN` Unicode escapes are decoded instead of leaving their `?` fallbacks, and `\lquote`, `\rquote`, `\ldblquote`, `\rdblquote`, `\emdash`, `\endash`, `\bullet`, `\~` and `\_` become their characters.

## [0.6.7] - 2026-12-10

### Added
- `Dockerfile.static`: the web service image linked statically against musl, on `distroless/static-debian12`. Same binaries, features and models as `Dockerfile`, with no glibc, libgcc or libssl in the runtime image, and 133 MB instead of 177 MB. It is an example to build yourself, not a published image. See `examples/WEB_SERVICE_GUIDE.md`.

### Fixed
- `extract_from_bytes` (and `Extractor::extract_from_bytes`) returned the parser's placeholder as `detection_confidence` instead of the detector's: for example 0.0 for Outlook MSG and email, and 1.0 for PDF. The web service's `/parse` endpoint reported the same values. It now reports the detector's confidence, as `extract_from_path` always did, or 1.0 when a MIME hint gave the type.
- ML OCR could deadlock when the first OCR call came from inside rayon tasks: `omniparse --parallel` on a batch of images (30 or more in testing) stopped with no CPU use and never finished, and `process_files_parallel` could do the same. While one worker loaded the models it picked up another file's job, which waited on the engine that worker was still building. The engine is now built on its own thread.

## [0.6.6] - 2026-12-10

### Changed
- Metadata keys are kept in sorted order (`Metadata` now uses a `BTreeMap`). `Metadata::keys()` and the JSON and YAML output list them alphabetically, so the same file gives byte-identical output on every run; before, the order changed from run to run. The values are unchanged, and the plain-text output was already sorted.

### Fixed
- Docs: the README and crate docs said "25+" (and "hundreds of") formats; the count is now 30+. The summary table in `SUPPORTED_FORMATS.md` was missing Markdown, EPUB, SVG, WebP and MP3, which ship in the default features.

## [0.6.5] - 2026-12-10

### Added
- Email messages (`.eml`, `message/rfc822`). `EmlParser` reads the message with the `mailparse` crate (0BSD): subject, sender, To/Cc/Bcc, the `Date` header, the message ID, the first plain-text part (or the first HTML part as text) and the attachment list with decoded sizes. The content and metadata keys match the Outlook MSG parser. Detection recognises an email from its header block, so the `.eml` extension is not needed and an 8-bit body does not stop it; a leading mbox `From ` line is skipped. Before this, emails were detected as CSS or plain text. Files are limited to 100 MB.

## [0.6.4] - 2026-12-10

### Added
- Outlook messages (`.msg`, `application/vnd.ms-outlook`). `MsgParser` reads the message's MAPI properties from its OLE2 container: subject, sender, To/Cc/Bcc recipients with their SMTP addresses, sent and received dates, the plain-text body (or the HTML body as text when there is no plain-text one) and the attachment list with sizes. The content is a `From:`/`To:`/`Date:`/`Subject:` header block followed by the body and the attachments. 8-bit strings are decoded in the message's code page. Detection recognises a message from its container entries, without needing the `.msg` extension. Files are limited to 100 MB, and at most 1000 recipients and 1000 attachments are read.
- `encoding_rs` and `codepage` are now direct dependencies; both were already built as dependencies of `calamine`.

## [0.6.3] - 2026-12-10

### Added
- gzip (`.gz`, `.tgz`, `.tar.gz`; `application/gzip`, `application/x-gzip`). `GzipParser` decompresses the file and hands the contents to the parser for their own type, so a `.tar.gz` lists its files and a `.csv.gz` extracts its CSV. The contents' type is detected from their bytes, with the file name stored in the gzip header deciding when the bytes only say plain text or unknown binary. The result adds `compression`, `inner_mime_type`, `original_filename`, `compressed_size` and `uncompressed_size` metadata. A file that would decompress to more than 256 MiB or 50 times its size, whichever is larger, is refused before it is decompressed; gzip inside gzip is not unpacked.

### Fixed
- PDF decompression bombs. lopdf, the raw-scan fallback and pdf-extract inflate FlateDecode streams with no size limit, so a 286 KB PDF whose content stream inflates to 280 MiB peaked at 287 MB. Before any tier runs, the parser now counts (without storing) what the non-image FlateDecode streams inflate to, and refuses the file past 256 MiB or 50 times the file size, whichever is larger. Image streams are not counted, since text extraction never decodes them; the raw scan now skips them too.

## [0.6.2] - 2026-12-10

### Changed
- `extract_from_path`, `extract_from_bytes` and `extract_from_path_async` reuse one lazily built extractor instead of building the detector and every parser on each call. A small in-memory extraction drops from about 3.3 µs to 0.2 µs; results are unchanged.
- `extract_from_path_async` runs detection and parsing on Tokio's blocking thread pool (`spawn_blocking`) instead of on the async worker thread, so a large or slow file no longer stalls other tasks on the runtime. It now reads the file through the same streaming path as `extract_from_path`, and its results are identical to it.

### Fixed
- TIFF: a next-IFD offset that leads back into the IFD chain (found by the `image` fuzz target, a 134-byte file whose IFD points to itself) made page counting loop forever. Counting now stops at an IFD it has already seen.
- Zip bombs in DOCX, ODT and EPUB. Their parsers never ran the ZIP-bomb check that PPTX, XLSX, ODS and ODP already use (over 500 MB uncompressed, or over a 100:1 ratio), so a 286 KB DOCX declaring a 280 MiB `document.xml` peaked at 896 MB. They now refuse it before inflating anything.
- Type detection read `mimetype` and `[Content_Types].xml` from a ZIP in full, before any parser's check ran; a bomb in `[Content_Types].xml` peaked at 768 MB. It now reads at most 256 bytes and 1 MiB of them.

## [0.6.1] - 2026-12-09

### Added
- `omniparse::jiff` re-exports the `jiff` crate, so `MetadataValue::DateTime` and `Metadata::created()` / `modified()` values can be named as `omniparse::jiff::Timestamp` without a separate dependency.

### Fixed
- TAR: a modification time too large for a signed 64-bit number (possible in GNU base-256 headers) was wrapped to a negative date such as `1969-12-31T23:59:59`; it is now reported as `unknown`.
- MIGRATION_v0.6.md: the exact jiff range end (9999-12-30T22:00:00Z) and which direction of JSON compatibility the exception applies to.
- CHANGELOG version links pointed at the wrong repository and stopped at 0.3.0.

## [0.6.0] - 2026-12-09

### Changed
- **Breaking: dates are `jiff::Timestamp`.** `MetadataValue::DateTime` and
  `Metadata::created()` / `modified()` use `jiff::Timestamp` instead of
  `chrono::DateTime<Utc>` (chrono is unmaintained, RUSTSEC-2026-0543).
  Serialized output is unchanged. See `MIGRATION_v0.6.md`.
- **Breaking: `MetadataValue` is `#[non_exhaustive]`.**
- CLI `--format yaml` uses `serde_norway` instead of the unmaintained
  `serde_yaml` (and its `unsafe-libyaml`, RUSTSEC-2024-0449). Output is
  byte-identical.

### Removed
- **Breaking:** `ocr::shared_engine()`, deprecated since 0.4.2. Use
  `ocr::try_shared_engine()`.

## [0.5.3] - 2026-12-09

### Changed
- **DOC tables come out one row per line.** Word ends both cells and rows
  with the same mark (0x07), so every mark used to become a tab and a whole
  table, plus the paragraph after it, ran together on one line. The parser
  now reads the paragraph property pages (PlcBtePapx / PapxFkp) and treats
  marks in row-end paragraphs (sprmPFTtp, or sprmPFInnerTtp for nested
  tables) as line ends: `a\t\tc\nd\te\t\n…`. Cells stay tab-separated,
  empty ones included. If the properties can't be read, the output is as
  before.

## [0.5.2] - 2026-12-09

### Fixed
- **A 1.5 KB XLSX could make the parser use hundreds of MB, up to ~3 GB.**
  Reading a sheet makes calamine build its full grid, empty cells
  included, so cells at A1 and XFD1000 ask for ~16 million cells
  (calamine's own cap is 100 million). XLSX workbooks over 10 million
  cells (`parsers::document::MAX_XLSX_CELLS`) now fail with a parse error
  before any grid is built. Each sheet is now read once instead of twice,
  so the size check costs no time overall.
- **With OCR on, a 3.6 KB image could be decoded to ~476 MB and run for
  minutes.** OCR decoded the pixels with only the `image` crate's default
  512 MB allocation limit. It now reads the size from the header first and
  refuses images over 40 million pixels (`ocr::MAX_OCR_PIXELS`, an A4 page
  at 600 dpi is ~35 MP), reporting `ocr_status=error`.
- **Otsu thresholding (the default OCR binarization) overflowed on large
  scans.** `imageproc::contrast::otsu_level` sums in u32, so over ~16.8
  million pixels at one bright level (a 20 MP scan of a white page)
  panicked in debug builds and gave a wrong threshold in release. omniparse
  now computes the Otsu level itself, in u64; results are unchanged
  otherwise.

## [0.5.1] - 2026-12-09

### Added
- **Fuzzing.** `fuzz/` holds cargo-fuzz targets for every parser family
  plus the full `extract_from_bytes` pipeline, seeded from `test_data/`
  (`fuzz/seed-corpus.sh`). `.github/workflows/fuzz.yml` runs each weekly
  and on demand, keeps the grown corpus in the Actions cache and uploads
  any crashing input. See `fuzz/README.md`.

### Fixed
- **A few KB of XLS could make the parser use over 1 GB.** calamine builds
  each sheet's full grid, empty cells included, when it opens an XLS file,
  and reading a sheet copies it. A 6.6 KB file with one cell at row 63,232,
  column 253 grew to ~16 million cells. XLS workbooks over 10 million cells
  (`parsers::document::MAX_XLS_CELLS`) now fail with a parse error
  before anything is allocated. Found by the `xls` fuzz target.
- **A few KB of image could make the parser allocate hundreds of MB.** The
  PNG, JPEG, TIFF and WebP parsers decoded every pixel just to report width,
  height and colour type; a 3.6 KB JPEG claiming 65065 x 2439 pixels peaked
  at ~457 MB. They now read the header only (OCR, when enabled, still
  decodes). An image whose header is valid but whose pixel data is corrupt
  now returns its metadata instead of an error. Found by the `image` fuzz
  target.
- **RTF title/author/subject were cut short, or the parser panicked, when
  `{\info}` held non-ASCII text.** A character count was used as a byte
  offset. Found by the new `rtf` fuzz target.

## [0.5.0] - 2026-12-09

Breaking only for library callers of the OCR API and for anyone still using
`OMNIPARSE_OCR_ML`; see [MIGRATION_v0.5.md](MIGRATION_v0.5.md).

### Removed
- **`OMNIPARSE_OCR_ML=1`** (deprecated in 0.3) no longer selects the ML
  backend. Setting it prints a one-shot notice; use `OMNIPARSE_OCR=ml`.

### Security
- **OCR features no longer pull in vulnerable `nalgebra` 0.30**
  (RUSTSEC-2026-0116, -0117). `imageproc` 0.23 → 0.27 also drops the
  unmaintained `rusttype`, `conv`/`custom_derive` and `paste`, so their
  `cargo-deny` exceptions are removed (#9).

### Changed
- **`image` 0.24 → 0.25 and `imageproc` 0.23 → 0.27.** The OCR API takes
  `image` types (`OcrEngine::recognize(DynamicImage)`, the `GrayImage`
  helpers in `ocr::preprocess`), so library callers of the `ocr`/`ocr-ml`
  features must build those images with `image` 0.25. Extraction through
  `extract_from_path`/`extract_from_bytes` and the CLI are unaffected.
- `image` is built with every format 0.24 enabled by default except AVIF,
  whose 0.25 encoder (`rav1e`) omniparse never used. `dirs` 5 → 6; the
  unused direct `rten-imageproc` dependency is removed.

### Fixed
- **Some small JPEG and TIFF images that failed to decode now parse**
  (`image` 0.25 decoders), e.g. the 1×1 `sample.jpg` and `sample.tiff`
  fixtures.
- **Classical OCR could panic on an image with no background pixels**
  (e.g. 1×1): `imageproc` 0.27's component labelling overruns its table
  then. omniparse pads such masks with a background border first.

## [0.4.5] - 2026-12-09

### Fixed
- **ML OCR (`ocr-ml`) could not download its models.** The `.rten` model
  files were removed from the upstream `ocrs-models` bucket (HTTP 403), so
  `ocr-ml` failed on first use and the Docker image build failed from 0.4.2
  on. omniparse now uses the upstream ONNX models (`text-detection.onnx`,
  `text-recognition.onnx`, ~12 MB), pinned by SHA-256, via `ocrs` 0.14 and
  `rten` 0.28. Text recognised from the test images is unchanged. Cached
  `.rten` files are no longer used; run `omniparse models download` again.
- **A tiny ODS file could exhaust memory.** `table:number-columns-repeated`
  was used as an unbounded loop count. Repeats now stop at the 16,384-column
  limit, and what repetition adds to a document is capped at 64 MB. Empty
  cells at the end of a row (LibreOffice pads rows this way) no longer add
  trailing commas, blank rows inside a table are kept as empty lines,
  blank rows at its end are dropped, and a repeated cell with text repeats
  its text.

### Changed
- **`ocr-ml` needs Rust 1.94** (`rten` 0.28; the ONNX loader starts at
  0.25, which already needs 1.94). Every other feature still builds on the
  crate's rust-version, 1.89.

## [0.4.4] - 2026-12-09

### Security
- **Dependencies with published advisories upgraded.** `zip` 0.6 → 9
  (RUSTSEC-2026-0367, -0368, -0369, -0429, -0545, -0548, and `zstd-safe`
  RUSTSEC-2026-0403 through it), `calamine` 0.24 → 0.40 (RUSTSEC-2026-0436,
  -0628: panics and unbounded allocation on crafted XLS/XLSB/ODS, including
  its CFB reader), `lopdf` 0.32 → 0.48 and `pdf-extract` 0.7 → 0.12
  (RUSTSEC-2026-0187: stack overflow on deeply nested PDF objects), and
  `quick-xml` 0.31 → 0.42 (RUSTSEC-2026-0194, -0195). Extracted text is
  unchanged; XML entity references are still resolved.
- `cargo-deny` now records why three unmaintained crates are accepted
  (`chrono`, `unsafe-libyaml` via `serde_yaml`, `ttf-parser` in opt-in
  OCR/`pdf-extract` features). None has a published vulnerability.

### Changed
- **MSRV is now Rust 1.89** (was 1.88): the fixed `calamine` and `zip`
  releases require it. Every feature, `ocr-ml` included, now builds on the
  crate's rust-version, and CI checks all features on 1.89.

## [0.4.3] - 2026-12-09

### Fixed
- **DOC tables with empty cells came out with cells shifted.** 0.4.2 read
  two cell marks in a row as the end of a table row, but an empty cell
  produces the same pair, so such rows were split and the next row's
  cells moved by one. Every cell and row-end mark is a tab again, as
  before 0.4.2, so each cell keeps its position.

## [0.4.2] - 2026-12-09

### Fixed
- **A bad `OMNIPARSE_OCR_PROTOTYPES` path terminated the host process.** The
  OCR engine called `std::process::exit(1)` from library code. The error is
  now returned: extraction succeeds with `ocr_status = "error"` and the
  message in `ocr_error`. New `omniparse::ocr::try_shared_engine()` returns
  `Result<&'static OcrEngine, &'static OcrError>`; `shared_engine()` is
  deprecated and panics instead of exiting.
- **ZIP archives and large ZIP-based documents were sent to the DOCX
  parser.** A catch-all "DOCX" magic pattern matched every ZIP that the
  container check didn't recognise, and path detection ran that check on
  only the first 8 KB, which can't be opened as an archive once a file is
  larger. So plain `.zip` archives, and every real XLSX, PPTX, ODT, ODS, ODP
  or EPUB over 8 KB, failed with `Failed to find document.xml`. Path
  detection now reads the archive directory from the whole file, the
  catch-all patterns are gone (unknown ZIPs are `application/zip`), and a
  ZIP that isn't a recognisable document but is named `.docx`/`.xlsx`/... is
  routed by its extension so that parser reports the problem.
- **Markdown files were extracted as plain text.** Path-based detection
  labelled any unrecognized UTF-8 file `text/plain` before the extension
  fallback could run, so `.md` never reached the Markdown parser. A
  `text/*` extension (`.md`, `.csv`, `.tsv`, `.css`, ...) now refines a
  plain-text guess. Non-text extensions still don't override content, so a
  `.json` file containing prose stays `text/plain`. Side effect: a
  single-column `.csv` now reaches the CSV parser, with
  `detection_confidence` 0.4 (extension) instead of 0.7.
- **Plain text with a comma in its first line was misdetected as CSV** and
  then failed in the CSV parser. This included the repo's own
  `test_data/text/sample.txt` ("Hello, World!"). Content is now treated as
  delimited data only when at least two rows have the same number (two or
  more) of comma- or tab-separated fields. The check understands quoting, so
  `"Smith, J"` counts as one field. A row cut off by the 8 KB detection
  sample is ignored. Text that fails this check extracts as `text/plain`
  instead of erroring; files with a `.csv` / `.tsv` extension still reach
  the CSV parser.
- **CSS `rule_count` / `selector_count` stopped after the first rule.**
  The analyzer never decremented its brace depth. `@import url("...")`
  entries are now included in `imports`, and `@import` preludes are no
  longer counted as selectors.
- **Legacy DOC and PPT text came from a printable-ASCII byte scan**, which
  missed UTF-16 text (Word's usual storage) and mixed in binary noise. DOC
  now reads the File Information Block and piece table (8-bit and UTF-16
  pieces, field codes removed); PPT follows the live document through the
  persist directory and reads slide text records, with output in the same
  `--- Slide N ---` format as PPTX and an exact `slide_count`. Title,
  subject, author and creation date come from `\x05SummaryInformation`.
  The byte scan remains as a fallback. New metadata key
  `legacy_parse_strategy` (`structured` / `byte_scan`); `parser_note` is now
  only set on the `byte_scan` path. Encrypted DOCs return
  `ParseError("File is password-protected or encrypted")`.
- **OLE2 (DOC/XLS/PPT) subtype detection searched the file for "Word" and
  "Book".** A spreadsheet containing the word "Word" was detected as
  `application/msword`, and path and byte detection could disagree (path
  looked at an 8 KB sample, bytes at the whole file). Detection now reads
  the container's root directory and matches exact stream names
  (`WordDocument`, `Workbook`/`Book`, `PowerPoint Document`); path and byte
  detection agree. New `omniparse::detection::magic::detect_ole2_container_type`.

### Added
- `tests/fixture_coverage_test.rs`: end-to-end `extract_from_path` tests for
  HTML, CSS, RTF, Markdown, XLSX, PPTX, ODS, ODP, SVG, WebP, MP3 and
  encrypted/corrupted XLSX. A missing fixture fails the test instead of
  being skipped.
- `examples/create_coverage_fixtures.rs` plus the generated fixtures
  (`test_data/text/sample.{html,css,rtf,md}`, `test_data/image/sample.{svg,webp}`,
  `test_data/audio/sample.mp3`). The previously ungenerated XLSX/PPTX/ODS/ODP
  fixtures are now committed too.
- `MIGRATION_v0.4.md`: upgrade notes from 0.2.x/0.3.x to 0.4.x, covering the
  missing `python` feature, `default-features = false` now dropping PDF,
  previously failing inputs that now succeed, and the `models` subcommand.
  `MIGRATION_v0.3.0.md` now points to it where 0.4 changed its advice.
- `.github/workflows/ci.yml`: `cargo fmt --check`, `cargo clippy
  --all-targets --all-features -D warnings`, tests with default, all and no
  default features, and an MSRV (1.88) check of every feature except
  `ocr-ml`, which needs Rust 1.89 because of `rten` 0.24. The codebase was
  reformatted and clippy-cleaned to pass it (no functional changes;
  formatting commit listed in `.git-blame-ignore-revs`).
- Real legacy Office fixtures (`test_data/document/sample.{doc,ppt,xls}`),
  generated from committed sources by `scripts/make_legacy_fixtures.sh`
  (LibreOffice), with end-to-end tests. The stub DOC/XLS/PPT writers in
  `examples/create_phase3_fixtures.rs` were removed. New dependency: `cfb`
  0.17 (MIT).

### Deprecated
- `omniparse::ocr::shared_engine()`: use `omniparse::ocr::try_shared_engine()`,
  which returns the engine's load error instead of panicking.

## [0.4.1] - 2026-06-08

### Changed

#### EPUB: swap GPL-3.0 `epub` crate for Apache-2.0 `rbook`
- Replaced the `epub` crate (License: **GPL-3.0**, copyleft) with
  [`rbook`](https://crates.io/crates/rbook) **0.7** (License: **Apache-2.0**).
  The `epub` crate shipped in the default feature set, so `cargo deny` flagged
  it as silently pulling strong copyleft into any downstream default build.
  `rbook` is permissive, so the `epub` feature stays **on by default** and keeps
  its name — only the underlying dependency changed.
- `rbook` supports EPUB 2 **and** 3 and walks readable content in canonical
  order. Extracted metadata is unchanged (title, author, publisher, language,
  description, publication_date, keywords, identifier, spine_count,
  resource_count) **except** `rights`, which has no typed accessor in `rbook`
  0.7 and is no longer emitted.

#### Documentation: corrected dependency license table
- Fixed several wrong entries in the README acknowledgments table so the
  listed licenses match what each crate actually publishes (the `epub` row
  previously claimed MIT but the crate was GPL-3.0). Corrections:
  `kamadak-exif` is **BSD-2-Clause** (not MIT/Apache); `calamine` and `zip`
  are **MIT** only; `cssparser` is **MPL-2.0** and `scraper` is **ISC**
  (previously conflated); `ocrs`/`rten` are **MIT OR Apache-2.0**.

### Added

#### Dependency license policy (`deny.toml` + CI)
- Added a [`cargo deny`](https://github.com/EmbarkStudios/cargo-deny) policy
  and GitHub Actions workflow. Only permissive licenses are allowed;
  GPL/AGPL/standalone-LGPL are rejected, so a copyleft dependency can no
  longer enter the tree unnoticed. Weak file-level MPL-2.0 is permitted only
  for the specific known crates via scoped exceptions. The check runs with
  all features enabled.
- Unmaintained/vulnerable advisories in the optional OCR stack
  (`imageproc` 0.23) are documented and ignored pending a dependency bump
  (see issue #9).

#### PDF robustness — three-tier lenient parsing
- `src/parsers/document/pdf.rs` now falls back automatically when
  `lopdf::Document::load_mem` errors. Tiers:
  1. **strict** — unchanged lopdf load.
  2. **repaired_xref** — scan backward for the last `%%EOF`, drop
     trailing bytes, retry strict load. Catches PDFs with HTTP-chunk
     garbage appended, double-`%%EOF` exports, broken linearization.
  3. **raw_scan** — walk `stream`/`endstream` byte ranges, flate-decode
     payloads, regex-extract `(literal) Tj` + `[...] TJ` operators.
     Recovers text from PDFs lopdf can't load at all.
- Every response carries `pdf_parse_strategy` metadata
  (`strict` / `repaired_xref` / `raw_scan`). Fallback tiers also set
  `pdf_parse_partial = true` and `pdf_parse_error = "<lopdf error>"`.
- `pdf_version` is now populated even in `raw_scan` (scanned from the
  `%PDF-X.Y` header — independent of trailer state).
- Eliminates the `"Failed to load PDF: Invalid file trailer"` 422 that
  previously rejected many real-world PDFs.
- **Garbage-output gate**: raw_scan output is rejected when it fails a
  "looks-like-text" heuristic (≥60% printable chars + at least one
  4-char alphanumeric run). PDFs that use custom font `/Encoding` or
  `/ToUnicode` CMaps, are encrypted, or use unsupported stream
  compression produce raw bytes that look like `"\u{1}\u{2}\u{3}..."` —
  those now surface as a parse error with a clear message instead of
  being returned as bogus content.
- **LZWDecode + ASCII85Decode filters** decoded in the `raw_scan` tier
  (via `weezl` + `ascii85` — both pure-Rust, no transitive baggage). The
  fallback now tries Flate → LZW → ASCII85 → uncompressed per stream and
  only feeds the operator scanner whichever output contains `Tj`/`TJ`
  tokens. Recovers text from older PDFs (LZW) and PostScript-style
  exports (ASCII85) that previously failed the gate.
- **4th-tier PDF fallback via `pdf-extract`** (new optional feature
  `pdf-extract`). Captures linearized PDFs and Identity-H + /ToUnicode
  CMap PDFs (Lucidchart exports, Word print-to-PDF, browser print-to-PDF)
  that lopdf-based tiers can't structurally parse. Runs only when the
  first three tiers fail and `strategy = "pdf_extract"` is set on the
  response.
- **`pdf` feature** (new, on by default). Wraps lopdf + weezl + ascii85;
  enable / disable PDF support with `--features pdf` /
  `--no-default-features`. Existing default-features users see no
  behavior change.
- **Acknowledgments**: README + lib.rs now credit lopdf, pdf-extract,
  weezl, ascii85, ocrs, rten, `rbook` (EPUB), and other pure-Rust
  libraries the parser tiers sit on, each with its correct license.
- **Maximal Docker image**: the published image now builds with every
  capability flag enabled:
  `ocr-ml ocr-train ocr-parallel pdf-extract async parallel` plus the
  default set (`pdf markdown svg webp epub mp3`). One image covers every
  input class without needing per-team rebuilds.

### Fixed

#### EPUB files were misdetected as DOCX
- `detect_openxml_type` only recognized the OpenDocument `mimetype` value, so
  an `.epub` (being a ZIP) fell through to the generic ZIP magic pattern and
  was misdetected as DOCX (`Failed to find document.xml`). EPUB now detects
  as `application/epub+zip` at 0.95 confidence and reaches the EPUB parser via
  the path/bytes flow. Added `test_data/document/sample.epub` so the EPUB
  parser test exercises a real fixture.

## [0.4.0] - 2026-05-12

### Added

#### OCR model management
- New `omniparse models` CLI subcommand with four actions: `download [--force]`,
  `verify`, `path`, `list`. Pre-fetch ML OCR models in CI / containers / air-
  gapped installs instead of relying on the silent first-run download. Requires
  the `ocr-ml` feature.
- Public API in `omniparse::ocr::ml`: `ModelSpec`, `MODELS` constant slice with
  pinned SHA-256 hashes, `prefetch_all`, `verify_all`, `list_models`,
  `ModelStatus`. The previously-unused `sha2` dependency is now wired into the
  download path: streamed hashes are compared to the pinned digest, and
  cached files are re-verified on every `MlOcrEngine::new()` call.
- `OcrError::ChecksumMismatch` now actually fires (was declared but never
  returned).

#### Unified OCR runtime gate
- `OMNIPARSE_OCR` is now tri-state: `off` / `classical` / `ml`. New
  `omniparse::ocr::OcrMode` enum and `omniparse::ocr::ocr_mode()` reader.
- Legacy `OMNIPARSE_OCR=1` + `OMNIPARSE_OCR_ML=1` is still honored but emits a
  one-shot stderr deprecation warning. Will be removed in 0.5.

#### Web service + container
- `examples/web_service.rs` now reads `OMNIPARSE_BIND` (default
  `127.0.0.1:3000`) so the minimal demo can be containerized without a
  code edit.
- **New `examples/web_service_prod.rs`** — production-grade Axum example
  targeting Google Cloud Run. Adds: structured Cloud Logging JSON output
  (severity, time, message, `logging.googleapis.com/trace`,
  `logging.googleapis.com/spanId`, labels), Prometheus `/metrics`
  endpoint, `/live` and `/ready` probes, `X-Cloud-Trace-Context`
  propagation, body-size + request-timeout + concurrency limits, panic
  catcher, request-id propagation, optional bearer-token auth, model
  pre-warm at startup, graceful shutdown sized for Cloud Run's 10 s
  SIGKILL window, and a `--healthcheck` mode so the binary itself works
  as the Docker `HEALTHCHECK` command on distroless.
- New project-root `Dockerfile`: cargo-chef-cached multi-stage build (planner →
  cook → builder → models → distroless runtime). ML OCR models are downloaded
  and SHA-256-verified at build time, then copied into the final image at
  `/opt/omniparse/models`. Final image runs distroless as UID 65532 with
  `web_service_prod` as `ENTRYPOINT`, listening on `PORT=8080`.
- `.dockerignore` and `docker-compose.yml` to make `docker compose up --build`
  the one-command local-dev path (port 8080 + healthcheck + 2 GB / 2 vCPU caps).
- `.github/workflows/release-docker.yml`: tag-triggered (`v*.*.*`) +
  `workflow_dispatch` multi-arch (`linux/amd64`, `linux/arm64`) build that
  publishes to `ghcr.io/<owner>/omniparse-web`. Uses GitHub Actions build cache.
- **Cloud Run deploy artifacts** at `deploy/cloud-run/`: `service.yaml`
  (Knative manifest with startup/liveness probes) and `deploy.sh` (creates
  the runtime service account, grants `logging.logWriter` /
  `monitoring.metricWriter` / `cloudtrace.agent`, deploys with
  `--no-allow-unauthenticated`, optionally grants `roles/run.invoker` to a
  caller service account).

#### OCR test fixtures
- `test_data/ocr/` ships pre-generated OCR-testable files (~48 KB total):
  `hello_world.png` / `.jpg`, `multi_line.png`, `scanned.pdf` (image-only).
  Each verifies cleanly with both classical and ML backends.
- New `examples/create_ocr_fixtures.rs` regenerates them with custom fonts
  / text. Pure Rust — uses `ab_glyph` for rasterization, `lopdf` for the
  image-only PDF wrapper.

### Changed
- README OCR section condensed to a 30-second quickstart; the long-form
  guide is now the single canonical reference in `OCR_GUIDE.md`.
- `OCR_GUIDE.md` restructured: "30-second start" block at the top, dedicated
  "Managing the model cache" section documenting the new CLI, all examples
  updated to the unified `OMNIPARSE_OCR=ml|classical` env var.

## [0.3.0] - 2026-04-22

### Added

#### Core improvements
- Cached default `ParserRegistry` via `std::sync::OnceLock`. New free function
  `parsers::default_registry()` returns a `&'static ParserRegistry` — hot paths
  no longer rebuild the registry on every call.
- Real EXIF extraction via `kamadak-exif` for JPEG and TIFF. New metadata keys:
  `camera_make`, `camera_model`, `software`, `artist`, `copyright`,
  `image_description`, `lens_model`, `orientation`, `iso`, `focal_length_mm`,
  `f_number`, `exposure_time_sec`, `exposure_bias`, `focal_length_35mm`,
  `datetime`, `datetime_original`, `datetime_digitized`, `gps_latitude`,
  `gps_longitude`.
- PNG zTXt and compressed iTXt now zlib-inflated via `flate2`; values are the
  decompressed text instead of a placeholder.
- HTML parser now extracts OpenGraph (`og_*`), Twitter Card (`twitter_*`),
  canonical URL (`canonical_url`), viewport, robots, http-equiv
  (`http_equiv_*`) meta tags, and heading-tag counts
  (`heading_h1_count` … `heading_h6_count`).
- PDF parser emits `pdf_version`, `encrypted`, `form_fields_count`,
  `annotations_count`, `attachments_count`, `page_layout`, `page_mode`,
  `modification_date`, `keywords`.
- ZIP/TAR parsers report `contains_unsafe_paths` after scanning entries for
  `..`, absolute paths, and Windows drive prefixes. New helper
  `utils::security::is_safe_archive_path` and constant `MAX_ARCHIVE_DEPTH`.
- ZIP parser now walks the archive in a single pass instead of three.

#### OCR subsystem (`ocr` Cargo feature, default off)
- New `omniparse::ocr` module implementing a pure-Rust classical OCR pipeline:
  preprocess (imageproc Otsu / median / Hough deskew) → layout
  (connected-component analysis) → recognize (hand-crafted 29-dim feature
  vector + 1-NN classifier over labeled prototypes) → postprocess (SymSpell
  dictionary correction).
- Bundled bitmap glyph prototypes for uppercase A–Z and digits 0–9.
- `OcrEngine`, `OcrEngineBuilder`, `OcrConfig`, `OcrOutput`, `RecognizedLine`,
  `TextRegion`, `Prototype`, and per-stage traits (`Preprocessor`,
  `LayoutAnalyzer`, `Recognizer`, `PostProcessor`).
- Standalone entry point `omniparse::ocr::extract_text_from_image(path)`.
- Image parsers (JPEG, PNG, TIFF) optionally run OCR at parse time when both
  the `ocr` feature is enabled and the `OMNIPARSE_OCR=1` environment variable
  is set. Populates `Content::Text` and `ocr_applied` / `ocr_confidence`
  metadata. When either condition is absent, image parsers behave identically
  to prior releases.
- Explicitly **no machine-learning runtime and no downloaded models**. Every
  reference is shipped in-crate.
- Runtime confidence filter: `OcrConfig::min_confidence` defaults to `0.15`,
  overridable via `OMNIPARSE_OCR_MIN_CONFIDENCE=<float>`. Lines below the
  threshold are dropped — noisy inputs yield empty text rather than garbage.
- New optional `ocr-train` Cargo feature adds a TTF/OTF glyph trainer
  (`omniparse::ocr::train`) backed by `ab_glyph`. `FeatureRecognizer` can now
  be seeded from a user-supplied font. `prototypes::save_prototypes_json` and
  `prototypes::load_prototypes_json` round-trip a labeled set to disk; the
  shared engine honors `OMNIPARSE_OCR_PROTOTYPES=<json-path>` to swap the
  runtime prototype set without rebuilding.
- New example `examples/train_prototypes.rs` wraps the end-to-end workflow:
  font + char set + pixel size → JSON prototype file.
- Line/word spatial grouping in `OcrEngine::recognize`: glyph regions are
  now clustered into lines by vertical overlap and ordered left-to-right
  within each line; word boundaries are inserted when horizontal gaps exceed
  40% of the line's median glyph width.
- Multi-scale training (`omniparse::ocr::train::train_multiscale` +
  `train_multiscale_from_path`) concatenates prototype sets across several
  pixel sizes. The `train_prototypes` example now accepts a comma-separated
  size list (e.g. `24,48,96`).
- New `omniparse::ocr::swt` module implementing the Stroke-Width Transform
  (Epshtein et al., CVPR 2010) as an alternative `LayoutAnalyzer`. Useful
  for photographic inputs where text-on-image segmentation floods the
  default connected-component analyzer.
- `OMNIPARSE_OCR_LAYOUT=cca|swt` env var picks the runtime layout analyzer
  on the shared engine.

#### New format parsers
- **Markdown** (`markdown` feature, on by default): `pulldown-cmark` 0.10
  driven. Strips formatting into plain text and emits title (first H1),
  heading counts per level, code-block count, link/image counts.
- **SVG** (`svg` feature, on by default): extracts `<title>`, `<desc>`,
  `viewBox`, root `width`/`height`/`xmlns`, all `<text>` nodes, and per-shape
  element counts (path, rect, circle, ellipse, line, polyline, polygon, g,
  use, image). Magic-byte detector tightened to require a literal `<svg`
  (the prior `<?xml` pattern swallowed every XML file).
- **WebP** (`webp` feature, on by default): dimensions, color type, and EXIF
  via the shared `kamadak-exif` helper. Integrates with the OCR hookup path.
- **EPUB** (`epub` feature, on by default): OPF metadata (title, author,
  publisher, language, identifier, publication_date, keywords, rights,
  description), spine/resource counts, and concatenated chapter text walked
  in reading order. Extension-based detection (`.epub`).
- **MP3** (`mp3` feature, on by default): ID3v1 / ID3v2 tags — title,
  artist, album, album_artist, genre, year, track, total_tracks, disc,
  duration_ms. Comment frames surface as `Content::Text`.
- New parser category `parsers::audio` scaffolded for future audio formats.

#### OCR robustness improvements
- **Sauvola adaptive binarization** (`BinarizeMode::Sauvola { window, k, r }`)
  plus `AdaptiveMean` mode. Integral-image based, O(W·H) per pass. Picks a
  per-pixel threshold from its local neighborhood — dramatically better than
  global Otsu on gradient-lit or shadowed inputs.
- **CLAHE** (contrast-limited adaptive histogram equalization) gated via
  `PreprocessConfig::clahe`. Bilinear-interpolated tile grid, configurable
  grid size and clip limit.
- **Morphological top-hat** background subtraction (`tophat_radius`),
  optional pre-binarization step.
- **Auto-rotation 90/180/270°** via `OcrConfig::auto_rotate` or
  `OMNIPARSE_OCR_AUTO_ROTATE=1`. Runs the pipeline four times and keeps the
  orientation with the highest `text_length × mean_confidence` score.
- **Color-based foreground segmentation** (`omniparse::ocr::color_seg`):
  pixel k-means, auto-picks the text cluster by size + luminance heuristics,
  returns a binary mask the layout stage can consume directly. Aimed at
  text-over-photo inputs.
- **k-NN voting** in `FeatureRecognizer` via `with_k(k)`. Top-k nearest
  neighbors vote with inverse-distance weights; still defaults to `k = 1`
  for backward compatibility.
- **Extended feature vector** (`FEATURE_COUNT` bumped from 29 to 32):
  average row crossings, average column crossings, approximate hole count
  (Euler number). **Breaking**: prototype JSON files generated against the
  old count fail to deserialize — retrain with the updated
  `train_prototypes` example.
- **Pre-recognition line grouping** utility
  (`layout::group_regions_into_lines`, `line_median_height`) exposed for
  downstream callers that want to normalize glyph size before classification.
- **Diagnostic image dumps**: set `OMNIPARSE_OCR_DEBUG_DIR=/path/to/dir` to
  write `01_input.png`, `02_preprocessed.png`, and `03_layout.png` (with
  detected region bounding boxes overlaid) on every `recognize()` call.
  Invaluable for tuning.

#### OCR: ML backend via `ocrs` + `rten`
- New optional `ocr-ml` Cargo feature pulls pure-Rust ML runtime (ocrs 0.12
  + rten 0.24). Backed by downloadable pre-trained detection + recognition
  models (~30 MB, one-time fetch to the user cache directory).
- `omniparse::ocr::ml::MlOcrEngine` wraps `ocrs::OcrEngine` and exposes the
  same `recognize(DynamicImage) -> OcrOutput` API as the classical path.
- Runtime dispatch: when `OMNIPARSE_OCR=1` AND `OMNIPARSE_OCR_ML=1` are
  both set and the crate is built with `--features ocr-ml`, image parsers
  route through the ML backend instead of the classical pipeline.
- Model cache directory defaults to `dirs::cache_dir()/omniparse/ocrs-models/`;
  override with `OMNIPARSE_OCR_MODELS=<path>`. Atomic `.part` → rename on
  download. No models are bundled in the crate (preserves crates.io size
  budget).
- Classical pipeline remains fully available and is still the default when
  the ML opt-in env var is unset, so existing deployments are unaffected.

#### OCR: neighbor-density region filter
- `layout::filter_by_neighbor_density` rejects isolated regions that lack
  enough co-linear similarly-sized neighbors (real text always appears in
  dense clusters). Wired via `OcrConfig::neighbor_density_min` /
  `OMNIPARSE_OCR_NEIGHBOR_MIN=<int>`.

#### OCR: scale normalization, advanced preprocess, script detection, caching
- **Per-line scale normalization** on the recognizer
  (`FeatureRecognizer::with_normalize_height` / `OMNIPARSE_OCR_NORMALIZE_HEIGHT=<px>`).
  Each region crop is resized to a canonical height (aspect-preserving)
  before feature extraction, compensating for the feature vector's residual
  scale sensitivity.
- **Bilateral filter** (`preprocess::bilateral_filter`,
  `OMNIPARSE_OCR_BILATERAL=<radius>`) — edge-preserving denoise. Keeps
  strokes sharp while smoothing flat noise.
- **Unsharp mask** (`preprocess::unsharp_mask`, `OMNIPARSE_OCR_UNSHARP=<amount>`)
  — amplifies edge contrast before binarization.
- **Script detection** (`omniparse::ocr::script`) — classifies characters
  into Latin / Cyrillic / Greek / Arabic / Hebrew / Han / Hiragana /
  Katakana / Hangul / Devanagari / Digit / Other. `OcrOutput::detected_script`
  reports the dominant script of the recognized text (excluding digits and
  punctuation).
- **Parallel per-region recognition** behind a new `ocr-parallel` Cargo
  feature (implies `ocr` + `parallel`). Regions get dispatched through
  rayon instead of a serial loop.
- **Result cache** (`omniparse::ocr::cache::OcrCache`, shared instance via
  `OMNIPARSE_OCR_CACHE_SIZE=<int>`, disabled via `OMNIPARSE_OCR_CACHE=0`).
  LRU cache keyed on a FNV-style 32-byte digest of the input bytes. Repeat
  calls with identical bytes reuse the prior result.

#### OCR: engine-integrated post-processing + prototype dedup
- **Bigram re-ranking wired into the engine** — `OcrConfig::bigram_rerank`
  flag + `OMNIPARSE_OCR_BIGRAM=1` env. When on, per-line character candidates
  run through `BigramRanker` before final text assembly.
- **Word-level beam search** (`postprocess::beam_search_line`) — Viterbi-like
  beam over per-glyph top-k candidates scored by recognition confidence +
  bigram log-prob + dictionary bonus. Produces the jointly best dictionary-
  aligned string across the line. Wired via `OcrConfig::beam_search` /
  `OMNIPARSE_OCR_BEAM=1`, `OMNIPARSE_OCR_BEAM_WIDTH=<int>`.
- **Stroke-width constancy filter** now applied automatically after layout
  analysis when `OcrConfig::stroke_width_cv_max` or `OMNIPARSE_OCR_SW_CV_MAX`
  is set. Drops layout regions whose ink has inconsistent stroke widths
  (photographic edges).
- **Text-line heuristic filter** (`layout::filter_text_lines`,
  `OcrConfig::text_line_filter` / `OMNIPARSE_OCR_LINE_FILTER=1`) — groups
  regions into lines and rejects lines with high glyph-height variance or
  abnormal inter-glyph spacing.
- **Prototype deduplication** (`prototypes::dedupe_prototypes`) via k-medoids
  per label. Shrinks multi-font × multi-scale prototype sets without
  materially hurting accuracy.

#### OCR: feature vector expansion + language-model re-ranking
- **FEATURE_COUNT bumped to 55** (breaking — retrain JSON prototypes). New
  features:
  - 7 Hu moment invariants (log-magnitude, scale/rotation/translation
    invariant)
  - 12 HOG-lite cells (3 horizontal zones × 4 gradient-orientation bins,
    L1-normalized per zone)
  - 4 skeleton topology values (endpoint ratio, junction ratio, skeleton
    length / area, longest horizontal skeleton run / width) via Zhang-Suen
    thinning
- `FeatureVec` type switched from `[f32; N]` to `Vec<f32>` so serde can
  derive Serialize/Deserialize for the larger vector. Length invariant
  enforced by every constructor.
- `FeatureRecognizer::distance_scale` default raised from 0.5 to 1.0 to
  compensate for the expanded dimensionality.
- **Per-glyph top-k alternatives** now surfaced on
  `RecognizedLine::alternatives` (dedupe by label, sort by distance). Used
  downstream by language-model re-ranking.
- **Character bigram re-ranker** (`omniparse::ocr::bigram::BigramRanker`).
  Bundled English bigram log-prob table, Viterbi over per-glyph candidate
  lists, combined score `α·recognition + β·bigram`. No external data
  files, no ML.
- **Stroke-width constancy filter**
  (`layout::filter_by_stroke_width_constancy`) — L1 distance transform over
  a binarized glyph image, rejects regions whose per-pixel stroke-width
  coefficient-of-variation exceeds a threshold. Useful post-CCA cleanup for
  photographic inputs.

#### OCR: training + validation tooling
- **Multi-font training** (`train::train_multifont_multiscale` +
  `train_multifont_multiscale_from_paths`). `train_prototypes` example now
  accepts a colon-separated font path list; the concatenated prototype set
  covers several typefaces in one JSON file.
- **Pipeline validator** (`examples/ocr_validate.rs`) — renders a known
  string with the supplied font at a user-chosen size, trains prototypes
  from the same font, runs the full pipeline, and reports per-character
  accuracy against the target. Use it to distinguish "pipeline bug" from
  "font/input mismatch" when real-world images produce garbage.

#### OCR: env wiring for every preprocess/recognizer knob
- `OMNIPARSE_OCR_BINARIZE=otsu|sauvola|adaptive_mean|disabled`
- `OMNIPARSE_OCR_BIN_WINDOW=<int>` (Sauvola/AdaptiveMean window)
- `OMNIPARSE_OCR_CLAHE=1`
- `OMNIPARSE_OCR_TOPHAT=<radius>`
- `OMNIPARSE_OCR_DESPECKLE=<radius>`
- `OMNIPARSE_OCR_K=<int>` (k-NN vote)
- `OMNIPARSE_OCR_POLARITY=1` (try both polarities per region)
- `OMNIPARSE_OCR_KDTREE=1` (build kd-tree over prototypes)
- `OMNIPARSE_OCR_LAYOUT` now accepts `mser` in addition to `cca` / `swt`.
- `OMNIPARSE_OCR_PROTOTYPES` now terminates the process with a descriptive
  error when the file is missing or fails to deserialize (previously fell
  back silently to bundled bitmaps, producing garbage-indistinguishable
  output).

#### OCR: new analyzers and algorithms
- **MSER** (`omniparse::ocr::mser::MserLayoutAnalyzer`) — Maximally Stable
  Extremal Regions. Two polarity passes by default. Typical alternative to
  SWT on photographic inputs.
- **Per-region polarity detection** — `FeatureRecognizer::with_both_polarities`
  extracts features from both the crop and its inversion, keeps the label
  with the smaller nearest-neighbor distance.
- **Layout NMS and filters** — `layout::iou`, `layout::nms_regions`,
  `layout::filter_text_regions`, `layout::merge_regions` for combining
  candidates across CCA / SWT / MSER into a single deduplicated set.
- **k-d tree nearest-neighbor** (`omniparse::ocr::kdtree::KdTree`).
  `FeatureRecognizer::build_kdtree` swaps the linear scan for a kd-tree —
  recommended when prototype counts exceed a few hundred.

#### OCR diagnostics and PDF hookup
- New `ocr::OcrAttempt` enum (`Disabled` / `NoTextFound` / `Error` /
  `Recognized`) surfaced via image parsers as structured metadata:
  `ocr_status`, `ocr_applied`, `ocr_confidence`, `ocr_regions`, `ocr_error`.
  Callers can now distinguish "OCR didn't run" from "OCR ran and found
  nothing" from "OCR errored out" — previously every non-success path
  silently produced `Content::None` with no trace.
- `ocr::run_ocr(bytes)` exposed as the structured-outcome API;
  `ocr::maybe_ocr` kept as a back-compat shim.
- PDF OCR Tier 1: when the PDF text layer is empty, the parser now walks
  every page's `/XObject` dictionary, extracts `Subtype = Image` streams
  whose filter is `DCTDecode` (JPEG), and OCRs each embedded image.
  Recognized text is concatenated with `[image N of M]` headers; diagnostic
  metadata includes `ocr_images_total` and `ocr_images_recognized`. Gated
  on the same `OMNIPARSE_OCR=1` runtime switch as image OCR. Unsupported
  filters (`JPXDecode`, `FlateDecode`, `CCITTFaxDecode`) are silently
  skipped for now.

#### Tests
- New `tests/enhancements_test.rs` and `tests/ocr_test.rs` covering the new
  behavior end-to-end.

### Changed
- **MSRV bumped to 1.88** — the internal codebase now uses stabilized
  `if let … && let` chains.
- `tests/parser_registration_test.rs` rewritten to check a required
  MIME-type list rather than a stale fixed count.
- `tests/cli_test.rs::test_cli_help_flag` assertion aligned with the clap
  `long_about` string.

### Breaking changes
- **TIFF parser**: the `tiff_ImageWidth`, `tiff_Make`, `tiff_DateTime`, … keys
  that previously emitted literal `"tag_{id}"` placeholder values have been
  removed. Real values are now available under the shared EXIF keys listed
  under "Added". Consumers reading the old keys will see `None`.
- **PNG parser**: `ztext_*` and compressed `itext_*` values changed from the
  literal string `"[compressed text]"` to the decompressed text. Consumers
  pattern-matching the placeholder must update.
- **JPEG parser**: `exif_present` is now only set when EXIF actually parses;
  malformed APP1 payloads no longer yield `exif_present = true`.

### Dependencies
- Added `kamadak-exif` 0.5 (direct).
- Added `flate2` 1.0 (direct; previously reached only transitively via `zip`).
- Added optional `imageproc` 0.23, `symspell` 0.5, `log` 0.4 (gated by the
  new `ocr` feature).

## [0.2.0] - 2025-11-18

### Added

#### New Format Support (9 formats)
- **HTML Parser**: Extract visible text and metadata from HTML documents
  - Extracts title, description, author, keywords from meta tags
  - Filters out script and style content
  - Preserves paragraph boundaries
  - Confidence: 0.70+

- **CSS Parser**: Analyze and extract metadata from CSS stylesheets
  - Counts CSS rules and selectors
  - Extracts @import statements
  - Returns raw CSS content
  - Confidence: 0.60+

- **RTF Parser**: Extract plain text from Rich Text Format documents
  - Strips RTF control words
  - Extracts metadata (title, author, subject, creation date)
  - Handles embedded objects gracefully
  - Confidence: 0.90+

- **XLSX Parser**: Extract data from modern Excel spreadsheets
  - Supports multiple sheets
  - Extracts calculated values (not formulas)
  - CSV-formatted output per sheet
  - Rich metadata (sheet names, counts, document properties)
  - Handles encrypted files with appropriate errors
  - Confidence: 0.95+

- **PPTX Parser**: Extract text from modern PowerPoint presentations
  - Extracts text from all slides
  - Includes speaker notes
  - Clear slide boundaries
  - Rich metadata (slide count, title, author, dates)
  - Confidence: 0.95+

- **ODS Parser**: Extract data from OpenDocument Spreadsheets
  - Supports multiple tables
  - Handles repeated cells and rows
  - CSV-formatted output per table
  - Metadata extraction (table names, counts, properties)
  - Confidence: 0.95+

- **ODP Parser**: Extract text from OpenDocument Presentations
  - Extracts text from all slides
  - Clear slide boundaries
  - Metadata extraction (slide count, title, author)
  - Confidence: 0.95+

- **XLS Parser**: Extract data from legacy Excel spreadsheets
  - Full sheet extraction using calamine library
  - CSV-formatted output
  - Metadata extraction
  - Confidence: 0.90+

- **DOC Parser**: Extract content from legacy Word documents
  - Basic text extraction from OLE2 structure
  - Metadata extraction (title, author, subject, dates)
  - Handles corrupted files with descriptive errors
  - Confidence: 0.90+

- **PPT Parser**: Extract text from legacy PowerPoint presentations
  - Basic text extraction from OLE2 structure
  - Metadata extraction (slide count, title, author)
  - Confidence: 0.90+

#### Enhanced Detection
- Improved magic bytes detection for all new formats
- HTML detection: `<!DOCTYPE html>`, `<html>`, `<HTML>` patterns
- RTF detection: `{\rtf` signature
- OLE2 detection with format-specific differentiation (DOC/XLS/PPT)
- OpenXML detection for XLSX/PPTX within ZIP archives
- OpenDocument detection for ODS/ODP

#### Performance Improvements
- All formats meet or exceed performance targets:
  - HTML (1 MB): < 100ms (actual: ~0.6ms)
  - XLSX (10K cells): < 500ms (actual: ~0.9ms)
  - PPTX (100 slides): < 1000ms (actual: ~0.6ms)
- Streaming support for large files
- Memory-efficient processing (< 100 MB for files under 50 MB)

#### Security Enhancements
- ZIP bomb protection for ZIP-based formats
- XML bomb protection (limited entity expansion)
- Maximum file size limits per format
- File structure validation before parsing
- Password-protected file detection with clear error messages

#### Documentation
- New [CLI_NEW_FORMATS_GUIDE.md](CLI_NEW_FORMATS_GUIDE.md) with examples for all new formats
- New [MIGRATION_GUIDE.md](MIGRATION_GUIDE.md) for upgrading to v0.2.0
- Updated [SUPPORTED_FORMATS.md](SUPPORTED_FORMATS.md) with comprehensive format details
- New [SECURITY_HARDENING.md](SECURITY_HARDENING.md) documenting security measures
- Performance reports and benchmarks
- Code coverage reports (80%+ coverage for new parsers)

#### Examples
- Added examples for all new formats in `examples/` directory
- HTML extraction example
- CSS extraction example
- RTF extraction example
- Spreadsheet extraction example (XLSX, XLS, ODS)
- Presentation extraction example (PPTX, PPT, ODP)
- Legacy Office format examples

### Changed
- Updated README.md with new format support and examples
- Enhanced error handling with format-specific error messages
- Improved API consistency across all parsers
- Standardized metadata field names (e.g., "author" consistently used)

### Dependencies
- Added `scraper` 0.18 for HTML parsing
- Added `cssparser` 0.31 for CSS parsing
- Added `calamine` 0.24 for Excel/spreadsheet support (XLS and XLSX)

### Fixed
- Consistent error handling for encrypted and corrupted files
- Proper handling of partial extraction scenarios
- Memory usage optimization for large files

## [0.1.0] - 2024-XX-XX

### Added
- Initial release
- Support for text formats (TXT, JSON, CSV, XML)
- Support for document formats (PDF, DOCX, ODT)
- Support for image formats (JPEG, PNG, TIFF)
- Support for archive formats (ZIP, TAR)
- CLI interface with multiple output formats
- Library API for Rust applications
- Async support (optional feature)
- Parallel processing (optional feature)
- Automatic type detection using magic bytes
- Rich metadata extraction

[Unreleased]: https://github.com/sirhco/omniparse/compare/v0.6.8...HEAD
[0.6.8]: https://github.com/sirhco/omniparse/compare/v0.6.7...v0.6.8
[0.6.7]: https://github.com/sirhco/omniparse/compare/v0.6.6...v0.6.7
[0.6.6]: https://github.com/sirhco/omniparse/compare/v0.6.5...v0.6.6
[0.6.5]: https://github.com/sirhco/omniparse/compare/v0.6.4...v0.6.5
[0.6.4]: https://github.com/sirhco/omniparse/compare/v0.6.3...v0.6.4
[0.6.3]: https://github.com/sirhco/omniparse/compare/v0.6.2...v0.6.3
[0.6.2]: https://github.com/sirhco/omniparse/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/sirhco/omniparse/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/sirhco/omniparse/compare/v0.5.3...v0.6.0
[0.5.3]: https://github.com/sirhco/omniparse/compare/v0.5.2...v0.5.3
[0.5.2]: https://github.com/sirhco/omniparse/compare/v0.5.1...v0.5.2
[0.5.1]: https://github.com/sirhco/omniparse/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/sirhco/omniparse/compare/v0.4.5...v0.5.0
[0.4.5]: https://github.com/sirhco/omniparse/compare/v0.4.4...v0.4.5
[0.4.4]: https://github.com/sirhco/omniparse/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/sirhco/omniparse/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/sirhco/omniparse/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/sirhco/omniparse/compare/v0.2.1...v0.4.1
[0.2.0]: https://github.com/sirhco/omniparse/releases/tag/v0.2.0
