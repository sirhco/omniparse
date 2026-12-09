# Remaining Gaps (ZIP detection, OCR exit, CI/lint, legacy Office) Design

## Goal

Close the four gaps found during the v0.2.1 regression review: plain ZIP
archives, and every ZIP-based document (XLSX, PPTX, ODF, EPUB) over 8 KB
extracted by path, are misdetected as DOCX and fail; OCR configuration errors kill the host
process, no CI runs tests or lints, and legacy DOC/PPT parsing is a raw byte
scan with no real fixtures. Each part ships as its own commit(s) in the order
below, so any part can be deferred without blocking the others.

## Context

Verified against branch `fix/coverage-fixtures-and-detection` at `56d74c3`.

**Part 1: ZIP detection**
- `src/detection/magic.rs` `get_magic_patterns()` has six patterns that are
  only the ZIP signature `[0x50,0x4B,0x03,0x04]` at offset 0:
  - two ahead of the generic ZIP entries: DOCX
    (`...wordprocessingml.document`) and ODT;
  - four after them, unreachable because the first match wins: XLSX, PPTX,
    ODS, ODP.

  The generic `application/zip` patterns are `PK\x03\x04`, `PK\x05\x06` and
  `PK\x07\x08`.
- `TypeDetector::detect_from_path` reads only the first 8192 bytes
  (`DETECTION_SAMPLE_SIZE`). `detect_openxml_type(data: &[u8])` calls
  `ZipArchive::new(Cursor::new(data))`. A truncated prefix has no
  end-of-central-directory record, so for any ZIP container over 8 KB the
  call fails and the function returns `None`.
  - Observed: a valid 25 KB XLSX (and a 25 KB EPUB) is detected by path as
    DOCX / MagicBytes, and extraction fails with
    `Failed to find document.xml`.
  - DOCX over 8 KB works only because of the bare DOCX pattern.
  - All committed ZIP-container fixtures are under 3.2 KB, so no test covers
    this.
- `src/detection/detector.rs` runs `detect_openxml_type()` (OpenXML, ODF and
  EPUB recognition) first, then `check_magic_bytes()`. Any ZIP that the first
  step doesn't recognize therefore matches the bare DOCX pattern.
  `TypeDetector::detect_from_path` and `Detector::detect(data, filename)` both
  follow this order. `detect_from_bytes(data)` takes no filename.
- `detector.rs` already has `refine_plain_text(&self, content_mime, path)`,
  which lets a `text/*` extension refine a `text/plain` content guess. It's
  called from `detect_from_path` and `Detector::detect`.
- Observed: `omniparse test_data/archive/sample.zip` fails with
  `Parse error: Failed to find document.xml`. So does
  `test_data/document/encrypted.xlsx` (a ZIP holding `EncryptionInfo` and
  `EncryptedPackage`).
- `tests/integration_test.rs::test_end_to_end_zip_extraction` accepts `Err`
  as a pass. `tests/fixture_coverage_test.rs::encrypted_and_corrupted_xlsx_fail_cleanly`
  asserts both XLSX stubs return `Err`.
- `src/parsers/archive/zip.rs` `ZipParser` handles `application/zip` and
  `application/x-zip-compressed`, and emits `file_count`.

**Part 2: OCR exit**
- `src/ocr/mod.rs` `pub fn shared_engine() -> &'static OcrEngine` builds the
  engine once through `static ENGINE: OnceLock<OcrEngine>`, reading many
  `OMNIPARSE_OCR_*` environment variables. If `OMNIPARSE_OCR_PROTOTYPES` is
  set and `prototypes::load_prototypes_json(&path)` fails, it prints to stderr
  and calls `std::process::exit(1)`. That's the only `process::exit` outside
  `src/main.rs`/`src/cli`.
- `pub fn run_ocr(bytes) -> OcrAttempt` calls `shared_engine().recognize(img)`
  on the classical path and maps engine errors to `OcrAttempt::Error(String)`.
  The only caller of `shared_engine()` in the repo is `run_ocr`.
- `src/parsers/image/mod.rs` maps `OcrAttempt::Error(msg)` to metadata
  `ocr_status = "error"`, `ocr_applied = false`, `ocr_error = msg`, and still
  returns `Ok`. `src/parsers/document/pdf.rs` sets `ocr_status` on its OCR
  path too.
- `src/ocr/error.rs` `OcrError` has a `Config(String)` variant.
- `MIGRATION_v0.3.0.md` says a bad `OMNIPARSE_OCR_PROTOTYPES` "terminates the
  process with a descriptive error".

**Part 3: CI and lint**
- `.github/workflows/` contains only `cargo-deny.yml` (push to `main`, every
  PR, `workflow_dispatch`) and `release-docker.yml`. No workflow runs
  `cargo test`, `cargo clippy` or `cargo fmt`.
- `cargo clippy --lib --all-features` reports 88 errors under `-D warnings`.
  57 of them are `collapsible_if`; the rest include `manual_range_contains`,
  `needless_range_loop`, `too_many_arguments`, `manual_div_ceil` and
  `derivable_impls`. Errors in tests and examples are hidden until the
  library compiles cleanly (one is visible: `approx_constant` in
  `tests/core_types_test.rs`).
- `cargo fmt --check` reports differences in 90 files.
- `Cargo.toml` declares `rust-version = "1.88"`; nothing verifies it.
- No test exercises the ML OCR path (`ocr::ml`), so `--all-features` tests
  need no model download.
- The `ocr-ml` feature depends on `rten 0.24.0` and `rten-simd 0.24.0`, which
  declare `rust-version = 1.89.0`. So `--all-features` does not build on 1.88.
  No dependency reachable with the other features (`async parallel markdown
  svg webp epub mp3 pdf pdf-extract ocr ocr-parallel ocr-train`) declares
  more than 1.88. This was checked over 212 packages.
- `cargo build --no-default-features --examples` fails today:
  `examples/create_coverage_fixtures.rs` uses `id3`, which is optional under
  the `mp3` feature. `Cargo.toml` has no `[[example]]` entries, so examples
  have no `required-features`.
- `Metadata.fields` is a `HashMap` (`src/core/result.rs`), so the key order in
  CLI JSON output varies between runs. The CLI JSON has no timing fields.
- `tests/performance_test.rs` asserts wall-clock limits (e.g. 10 MB in under
  500 ms) in debug test builds.

**Part 4: Legacy Office**
- `src/parsers/document/doc.rs` (`DocParser`, MIME `application/msword` and
  `application/doc`) and `src/parsers/document/ppt.rs` (`PptParser`) check the
  OLE2 signature, then extract text by scanning for runs of printable ASCII
  (`extract_readable_text`). They find metadata by matching byte patterns.
  Metadata keys today: DOC `title`, `author`, `subject`, `parser_note`; PPT
  the same plus `slide_count` (estimated by `estimate_slide_count`). Both
  return `ParseError("Unable to extract text from ... file ...")` when the
  scan finds nothing.
- `src/parsers/document/xls.rs` (`XlsParser`) uses calamine
  (`open_workbook_auto_from_rs`), maps password/encryption errors to
  `ParseError("File is password-protected or encrypted")`, and emits
  `sheet_count`, `sheet_names`, `total_rows`, `max_columns`.
- `examples/create_phase3_fixtures.rs` has `create_sample_xls`,
  `create_sample_doc` and `create_sample_ppt`. They write stub files that the
  parsers reject (`File too small to be a valid XLS file`, `Unable to extract
  text from DOC file`, and so on). No `.doc`/`.xls`/`.ppt` fixture is
  committed.
- `test_data/document/sample.odt`, `sample.ods` and `sample.odp` are
  committed. The `cfb` crate is not in the dependency tree. `deny.toml`
  allows `MIT`. LibreOffice is not installed on the dev machine.
- `core::Error` variants: `Io`, `UnsupportedFormat`, `CorruptedFile`,
  `ParseError`, `DetectionFailed`, `PartialExtraction`.

## Scope and Non-Goals

- In:
  - routing ZIP-based files correctly
  - fallible OCR engine initialization
  - a repo-wide fmt pass, clippy cleanup and a CI workflow
  - structured DOC and PPT text extraction with real DOC/XLS/PPT fixtures
- Out:
  - PPT speaker notes
  - DOC formatting, tables as structure, or embedded objects
  - the XLS parser's logic (it only gains fixtures and tests)
  - DOCX/XLSX/PPTX encryption detection
  - `empty.zip` handling (it currently fails with `Invalid zip header`)
  - a CI OS matrix, coverage reporting, benchmarks in CI
  - removing `shared_engine()`
  - a release or version bump

## Global Constraints

- Edition 2024. MSRV stays `rust-version = "1.88"` for every feature except
  `ocr-ml`, which needs Rust 1.89 (rten 0.24). The `ocr-ml` requirement is
  documented, not enforced by CI.
- Pure Rust, no FFI, no system libraries at build or run time.
- New dependencies must pass the existing `deny.toml` (`cargo deny check`).
  The only new runtime dependency is `cfb = "0.17"` (MIT, rust-version 1.74).
- No breaking change to the public API: existing `pub` items keep their
  signatures. Deprecations use `#[deprecated(since = "0.4.2", note = ...)]`.
- Existing metadata keys keep their names and value types. The one
  deliberate exception: DOC/PPT emit `parser_note` only on the `byte_scan`
  fallback, because it describes the limits of that path. This is recorded in
  `CHANGELOG.md`.
- CI must not download network resources beyond crates and toolchains (in
  particular no ML OCR models).
- Mechanical commits (reformat, `clippy --fix`) contain no other changes.
- Every fixture is generated from sources in this repo: no third-party sample
  files.

## Requirements

**Part 1: ZIP detection**
- R1: A ZIP that is not OpenXML, ODF or EPUB is detected as `application/zip`
  by `detect_from_path`, `Detector::detect` and `detect_from_bytes`.
- R2: `extract_from_path("test_data/archive/sample.zip")` returns `Ok` with
  `mime_type == "application/zip"` and `file_count == 2`.
- R3: When content detection yields `application/zip` and the path or
  filename extension is one of `docx`, `xlsx`, `pptx`, `odt`, `ods`, `odp` or
  `epub`, the detected MIME type is that extension's type, with
  `DetectionMethod::Extension`. Bytes with no filename stay
  `application/zip`.
- R4: `extract_from_path` on `test_data/document/encrypted.xlsx` and
  `corrupted.xlsx` returns `Err`, and the error does not mention
  `document.xml`.
- R5: Real DOCX, XLSX, PPTX, ODT, ODS, ODP and EPUB fixtures are detected as
  before (no change in detected MIME type).
- R5a: Path detection identifies ZIP-based documents of any size. A DOCX,
  XLSX, PPTX, ODT and EPUB each larger than 8 KB is detected by
  `detect_from_path` as its own MIME type, with `DetectionMethod::MagicBytes`
  and confidence 0.95, both with its correct extension and with no extension.
  `extract_from_path` on the XLSX returns its sheet text.

**Part 2: OCR exit**
- R6: `omniparse::ocr::try_shared_engine() -> Result<&'static OcrEngine, &'static OcrError>`
  exists. When `OMNIPARSE_OCR_PROTOTYPES` names a file that can't be loaded,
  it returns `Err(OcrError::Config(msg))`, and `msg` contains the path and
  the load error.
- R7: No code under `src/` outside `src/main.rs` and `src/cli/` calls
  `std::process::exit`.
- R8: With `OMNIPARSE_OCR=classical` and a prototype path that can't be
  loaded, extracting `test_data/ocr/hello_world.png` returns `Ok`, with
  metadata `ocr_status = "error"`, `ocr_applied = false`, and an `ocr_error`
  that contains the prototype path.
- R9: `shared_engine()` keeps its signature, is marked
  `#[deprecated(since = "0.4.2")]`, and panics (does not exit) on a
  configuration error, with the same message as R6.

**Part 3: CI and lint**
- R10: `cargo fmt --all --check` passes.
- R11: `cargo clippy --all-targets --all-features -- -D warnings` passes.
  Each `#[allow(clippy::...)]` added by this work sits on a single item and
  has a comment giving the reason. There is no crate-level
  `#![allow(clippy::...)]`.
- R12: The reformat and clippy commits change no behavior. `cargo test` and
  `cargo test --all-features` pass with the same number of tests as before
  them. `scripts/compare_cli_json.py` reports no difference between the CLI
  `--format json` output of the before and after binaries for every file in
  `test_data/`. It compares parsed JSON values, so key order is ignored.
- R13: `.git-blame-ignore-revs` lists the reformat commit's hash as it exists
  on `main`. The PR is merged with a merge commit, as this repo's history
  does, so the hash is preserved. If it is squashed or rebased, the hash is
  corrected in a follow-up commit on `main`.
- R13a: `cargo build --no-default-features --all-targets` succeeds. Every
  example that needs an optional feature declares it via
  `[[example]] required-features` in `Cargo.toml`.
- R14: `.github/workflows/ci.yml` runs on push to `main`, `pull_request` and
  `workflow_dispatch`, with these jobs:
  - `cargo fmt --all --check`
  - `cargo clippy --all-targets --all-features -- -D warnings`
  - `cargo test`
  - `cargo test --all-features`
  - `cargo test --no-default-features`
  - `cargo build --no-default-features --all-targets` (R13a), run as part of
    the `--no-default-features` test entry
  - on toolchain `1.88`: `cargo check --all-targets --features "async parallel
    markdown svg webp epub mp3 pdf pdf-extract ocr ocr-parallel ocr-train"`
- R15: The test jobs pass with no ML model cache present (no network model
  download).

**Part 4: Legacy Office**
- R16: `test_data/document/sample.doc`, `sample.xls` and `sample.ppt` are
  real files produced by LibreOffice. They're regenerated by
  `scripts/make_legacy_fixtures.sh` from `test_data/document/sample.ods`,
  `sample.odp` and a new `test_data/document/legacy_source.html`.
  `legacy_source.html` contains the string `naïve café — 東京`.
- R17: Extracting `sample.doc` returns text that contains every paragraph of
  `legacy_source.html`'s body, including `naïve café — 東京`, with no field
  codes and no control characters other than `\n` and `\t`. Metadata
  includes `legacy_parse_strategy = "structured"` and the document `title`
  from `\x05SummaryInformation`.
- R18: Extracting `sample.ppt` returns text in `--- Slide N ---` blocks that
  matches the slide text of `sample.odp` (`Welcome to Our Presentation`,
  `Point 3: Conclusion`, `Questions?`), with `slide_count == 3` and
  `legacy_parse_strategy = "structured"`.
- R19: Extracting `sample.xls` returns the cell text of `sample.ods`
  (`Alice,30,New York` and `Gadget,29.99`) with `sheet_count == 2`.
- R20: When a valid OLE2 file is missing a required stream, has a pre-Word-97
  FIB, or has a malformed piece table or record tree, DOC/PPT extraction falls
  back to the byte scan and sets `legacy_parse_strategy = "byte_scan"` and
  `parser_note`. It errors only if both strategies produce no text.
- R21: A DOC whose FIB has the `fEncrypted` bit set returns
  `Err(ParseError("File is password-protected or encrypted"))`.
- R22: `examples/create_phase3_fixtures.rs` no longer writes DOC/XLS/PPT
  stubs.

## Design

### Part 1: ZIP detection (`src/detection/magic.rs`, `src/detection/detector.rs`)

- **Remove all six bare-signature patterns** (DOCX, ODT, XLSX, PPTX, ODS,
  ODP) from `get_magic_patterns()`. Unrecognized ZIPs fall through to the
  existing `application/zip` patterns (R1).
- **Recognize containers from the whole file** (R5, R5a). Split
  `detect_openxml_type` in `magic.rs` into:
  - `pub fn detect_zip_container_type<R: Read + Seek>(reader: R) -> Option<String>`:
    the current body, generic over the reader. `ZipArchive::new` seeks to the
    central directory at the end of the file, so the cost is the directory,
    not the file size.
  - `pub fn detect_openxml_type(data: &[u8])`: keeps its signature, and
    delegates with `Cursor::new(data)`.

  In `detect_from_path`, when the sample starts with `PK\x03\x04`, call
  `detect_zip_container_type(File::open(path)?)` instead of passing the
  8 KB buffer. `Detector::detect` and `detect_from_bytes` already hold the
  full byte slice, so they are unchanged.
- **Add `fn refine_generic_zip(&self, mime: &str, path: &Path) -> Option<DetectionResult>`**
  next to `refine_plain_text`.
  - If `mime == "application/zip"` and `detect_from_extension(path)` returns
    one of the seven ZIP-container types listed in R3, return that type with
    `DetectionMethod::Extension` and the extension confidence.
  - Otherwise return `None`.
  - Call it at the magic-bytes step of `detect_from_path` and
    `Detector::detect` (the latter only when `filename` is `Some`).
    `detect_from_bytes` is unchanged.
  - This satisfies R3 and R4: `encrypted.xlsx` and `corrupted.xlsx` reach
    `XlsxParser`, which fails with a calamine error rather than DOCX's
    `document.xml` error. If an XLSX error message mentions `document.xml`,
    the fix belongs in the XLSX parser.
- **Tests:**
  - `test_end_to_end_zip_extraction` asserts `Ok` and `file_count`.
  - New `fixture_coverage_test.rs::zip_fixture` (R2).
  - New detection tests in `tests/type_detection_test.rs`:
    - a plain ZIP by bytes and by path;
    - a non-OpenXML ZIP named `x.docx` → DOCX type;
    - OpenXML `sample.docx` unchanged (R1, R3, R5).
  - New large-container tests for R5a: at test time, copy each of
    `sample.docx`, `sample.xlsx`, `sample.pptx`, `sample.odt` and
    `sample.epub` into a tempdir and append a stored 20 KB entry
    (`pad.bin`) with the `zip` crate's `ZipWriter::new_append`. Assert
    detection with the real extension and with the extension removed, then
    extract the XLSX.
- **Docs:** `CHANGELOG.md` Unreleased (Fixed: plain ZIPs detected as DOCX)
  and `MIGRATION_v0.4.md` section 3 (a row for plain ZIP archives:
  `ParseError("Failed to find document.xml")` → parsed).

### Part 2: OCR exit (`src/ocr/mod.rs`)

- **Move the body of the `get_or_init` closure** into
  `fn build_engine_from_env() -> Result<OcrEngine, OcrError>`. The prototype
  load failure returns `OcrError::Config(format!(...))`, reusing the current
  stderr text (which includes the path and the retrain hint) and dropping the
  `eprintln!` and `exit`. Other environment handling is unchanged.
- **Add `static ENGINE: OnceLock<Result<OcrEngine, OcrError>>`** and
  `pub fn try_shared_engine() -> Result<&'static OcrEngine, &'static OcrError>`,
  which returns `ENGINE.get_or_init(build_engine_from_env).as_ref()`. A
  configuration error is cached for the life of the process, matching
  today's read-once behavior. (R6, R7)
- **`shared_engine()`** gets `#[deprecated(since = "0.4.2", note = "use try_shared_engine")]`.
  Its body becomes
  `try_shared_engine().unwrap_or_else(|e| panic!("{e}"))`. (R9)
- **`run_ocr`** calls `try_shared_engine()`. `Err(e)` returns
  `OcrAttempt::Error(format!("engine config: {e}"))`, which the existing image
  and PDF paths turn into `ocr_status = "error"` plus `ocr_error`. (R8)
- **Test:** new test binary `tests/ocr_config_error_test.rs`,
  `#![cfg(feature = "ocr")]`, with exactly **one** `#[test]` function. A
  separate binary is needed because the engine `OnceLock` is global to the
  process. A single test avoids parallel threads racing to initialize it.
  1. Set `OMNIPARSE_OCR=classical` and
     `OMNIPARSE_OCR_PROTOTYPES=<tempdir>/missing.json` with
     `unsafe { std::env::set_var(..) }`. Edition 2024 requires `unsafe`; it's
     sound because no other thread exists yet.
  2. Assert R6 on `try_shared_engine()`.
  3. Assert R8 on extracting `hello_world.png`.
  4. Assert R9: `#[allow(deprecated)] shared_engine()` inside
     `catch_unwind` panics.
- **Docs:**
  - `MIGRATION_v0.3.0.md`: "terminates the process" becomes "reported as
    `ocr_status = "error"` with `ocr_error`".
  - `CHANGELOG.md` Unreleased: the fix and the deprecation.

### Part 3: CI and lint

Six commits, numbered 0–5, in this order:

0. **Behavior-check tooling and example features:**
   - `scripts/compare_cli_json.py <old-bin> <new-bin> <dir>`: runs
     `--format json` with each binary on every file under `<dir>`, parses
     stdout with `json.loads`, and prints every file where the exit code or
     the parsed value differs. If stdout is not valid JSON (the CLI failed),
     it compares the exit code and the raw stderr text instead. Run it with
     `python3 -I`.
   - Add `[[example]] name = ... required-features = [...]` for every example
     that fails `cargo build --no-default-features --examples`. Known today:
     `create_coverage_fixtures` → `["mp3"]`. Then audit the rest (R13a).


1. **`cargo fmt --all`**, reformat only (R10).
2. **`.git-blame-ignore-revs`** with commit 1's hash (R13).
3. **`cargo clippy --fix --all-targets --all-features --allow-dirty`**,
   mechanical only.
4. **Manual clippy fixes** until R11 holds, including test and example
   lints. For lints that are wrong for the code (expected:
   `needless_range_loop` in OCR math, `too_many_arguments`), add an item-level
   `#[allow(clippy::<lint>)] // <reason>`.

**Behavior check (R12).** Before commit 1:
- run `cargo build --release`, then copy `target/release/omniparse` to a
  temp path;
- record the test counts from `cargo test` and `cargo test --all-features`.

After commit 4:
- rebuild and run `python3 -I scripts/compare_cli_json.py <old> <new> test_data`;
- compare the test counts.

**Commit 5: `.github/workflows/ci.yml`** (R14). Triggers match
`cargo-deny.yml`. Each job is on `ubuntu-latest`, uses
`dtolnay/rust-toolchain` and `Swatinem/rust-cache@v2`, and has
`permissions: contents: read`.

| Job | Toolchain | Steps |
| --- | --- | --- |
| `fmt` | stable + rustfmt | `cargo fmt --all --check` |
| `clippy` | stable + clippy | `cargo clippy --all-targets --all-features -- -D warnings` |
| `test` | stable | matrix `features: ["", "--all-features", "--no-default-features"]` → `cargo build --all-targets ${{ matrix.features }}` then `cargo test ${{ matrix.features }}` (the `--no-default-features` entry covers R13a) |
| `msrv` | `1.88` | `cargo check --all-targets --features "async parallel markdown svg webp epub mp3 pdf pdf-extract ocr ocr-parallel ocr-train"` (everything except `ocr-ml`) |

**Model check (R15).** Locally, run the `--all-features` tests with
`HOME`/`XDG_CACHE_HOME` pointed at an empty temp directory and the network
blocked (e.g. `CARGO_NET_OFFLINE=true` after fetching), and confirm no
`ocrs-models` directory is created.

### Part 4: Legacy Office

**`src/parsers/document/ole.rs`** (new; depends on `cfb`). Used by `doc.rs`
and `ppt.rs`:
- `pub(crate) fn open(data: &[u8]) -> Result<cfb::CompoundFile<Cursor<&[u8]>>>`:
  maps errors to `CorruptedFile`.
- `pub(crate) fn read_stream(cf, name: &str) -> Option<Vec<u8>>`
- `pub(crate) fn summary_info(cf) -> Vec<(String, MetadataValue)>`: parses
  the `\x05SummaryInformation` property set. Mapping:
  - PIDSI_TITLE (2) → `title`
  - PIDSI_SUBJECT (3) → `subject`
  - PIDSI_AUTHOR (4) → `author`
  - PIDSI_CREATE_DTM (12) → `creation_date` as `MetadataValue::Text` in
    ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`), matching `docx.rs`/`pptx.rs`/`odt.rs`

  Handles VT_LPSTR (code page from PID 1), VT_LPWSTR and VT_FILETIME. Unknown
  or malformed properties are skipped.

**`src/parsers/document/doc.rs`**
1. Open the OLE2 container with `ole::open` and read the `WordDocument`
   stream.
2. Parse the FIB.
   - Check `wIdent == 0xA5EC`.
   - Read the flags word at offset `0x0A`: `fEncrypted` is `0x0100` and
     `fWhichTblStm` is `0x0200`. If encrypted, return the R21 error.
   - Require `nFib >= 0x00C1` (Word 97 or later) and `cbRgFcLcb >= 0x5D`;
     otherwise fall back (Word 6/95 files share `wIdent` but use a
     different FIB).
   - Locate `fcClx`/`lcbClx` at index 33 of `FibRgFcLcb97`, reached by walking
     `csw`/`cslw`/`cbRgFcLcb` rather than a hard-coded offset.
3. Read the CLX from `1Table` or `0Table`. Skip `Prc` entries (`0x01`). Read
   `Pcdt` (`0x02`) → `PlcPcd`: n+1 CPs and n 8-byte PCDs.
4. For each piece: `fc = FcCompressed & 0x3FFFFFFF`, and
   `fCompressed = bit 30`.
   - Compressed: bytes at `fc/2`, length `cpLen`, decoded as cp1252, with the
     0x80–0x9F table from MS-DOC.
   - Otherwise: UTF-16LE at `fc`, length `cpLen * 2`.
5. Post-process:
   - `\r` → `\n`, `0x07` → `\t`, `0x0B` → `\n`, `0x0C` → `\n`.
   - Field codes: drop text between `0x13` and its matching `0x14`, and keep
     the text between `0x14` and `0x15`. A field with no `0x14` separator is
     dropped entirely. Fields can nest, so use a depth stack.
   - Drop remaining C0 controls except `\n`/`\t`.
   - Trim trailing whitespace.
6. Metadata: `summary_info` + `legacy_parse_strategy = "structured"`
   (no `parser_note`).
7. If steps 1–5 fail for a non-encryption reason, run the existing
   `extract_text`/`extract_metadata` byte scan and set
   `legacy_parse_strategy = "byte_scan"` and `parser_note` (R20).

**`src/parsers/document/ppt.rs`**
1. Read the `Current User` and `PowerPoint Document` streams.
2. Find the live document, so that stale records left by incremental saves
   are ignored:
   - `CurrentUserAtom.offsetToCurrentEdit` → `UserEditAtom` (`0x0FF5`);
   - its `offsetPersistDirectory` → `PersistDirectoryAtom` (`0x1772`), which
     maps persist IDs to stream offsets (later edits override earlier ones,
     following `offsetLastEdit`);
   - `UserEditAtom.docPersistIdRef` → the `DocumentContainer` (`0x03E8`) offset.

   If `Current User` is missing or inconsistent, use the last
   `DocumentContainer` in the stream.
3. Walk records inside that `DocumentContainer`. Each record has an 8-byte
   header: `recVerInstance` u16, `recType` u16, `recLen` u32. `recVer == 0xF`
   marks a container: recurse into it, bounded by `recLen`. A record that runs
   past its parent is malformed, so fall back.
4. Inside `SlideListWithText` (`0x0FF0`) with instance 0 (slides):
   - each `SlidePersistAtom` (`0x03F3`) starts a new slide;
   - `TextCharsAtom` (`0x0FA0`, UTF-16LE) and `TextBytesAtom` (`0x0FA8`)
     append text lines to the current slide. `TextBytesAtom` holds the low
     byte of each UTF-16 code unit, so each byte maps to `U+00XX`
     (ISO-8859-1), not cp1252;
   - `\r` and `0x0B` inside text become `\n`.
5. Output `--- Slide N ---\n<text>` blocks joined by a blank line, the same
   format as `pptx.rs`. `slide_count` = number of `SlidePersistAtom` in the
   slide list.
6. Metadata: `summary_info` + `legacy_parse_strategy = "structured"` (no
   `parser_note`). Same fallback as DOC (R20).

**Fixtures.** `scripts/make_legacy_fixtures.sh` (bash) checks that `soffice`
exists, then runs `soffice --headless --convert-to <fmt> --outdir test_data/document <src>`
three times. The HTML conversion passes `--infilter="HTML (StarWriter)"` so
the file opens in Writer rather than Writer/Web, which can't export to the
Word 97 filter.
- `legacy_source.html` → `doc:MS Word 97`
- `sample.odp` → `ppt:MS PowerPoint 97`
- `sample.ods` → `xls:MS Excel 97`

and renames `legacy_source.doc` to `sample.doc`. `legacy_source.html` has a
`<title>`, at least three paragraphs, one of which contains
`naïve café — 東京`, and one hyperlink (which becomes a field in DOC).
Generated binaries are committed. The developer installs LibreOffice once
(`brew install --cask libreoffice`). Remove `create_sample_xls`,
`create_sample_doc` and `create_sample_ppt` from `create_phase3_fixtures.rs`
(R22).

**Tests.**
- `tests/fixture_coverage_test.rs` gains `doc_fixture`, `ppt_fixture` and
  `xls_fixture` (R17–R19).
- Unit tests in `doc.rs`, using byte buffers assembled in the test:
  - piece decoding for compressed and UTF-16 pieces;
  - nested field stripping;
  - the encrypted flag → R21 error.
- Unit tests in `ppt.rs`:
  - the record walk over a hand-built container with two slides;
  - an overrunning record → `byte_scan` fallback (R20).
  - The fallback test inputs for both DOC and PPT must contain a printable
    ASCII run of at least 3 characters that passes `is_likely_text`, so the
    byte scan has something to return.
- `ole.rs`: `summary_info` on the `sample.doc` fixture.

## Acceptance Criteria

- R1 → `type_detection_test` asserts `application/zip` for a plain ZIP via
  bytes, path, and `detect(data, Some("a.zip"))`;
  `omniparse --detect-only test_data/archive/sample.zip` prints
  `application/zip`.
- R2 → `fixture_coverage_test::zip_fixture` and
  `integration_test::test_end_to_end_zip_extraction` pass with `Ok` and
  `file_count == 2`.
- R3 → `type_detection_test` asserts that a non-OpenXML ZIP saved as `x.docx`
  detects as the DOCX MIME type with `DetectionMethod::Extension`, and the
  same bytes via `detect_from_bytes` detect as `application/zip`.
- R4 → `fixture_coverage_test::encrypted_and_corrupted_xlsx_fail_cleanly`
  additionally asserts `!err.to_string().contains("document.xml")`.
- R5a → `type_detection_test` large-container tests (20 KB-padded DOCX,
  XLSX, PPTX, ODT, EPUB, each with and without extension) assert MIME type,
  `MagicBytes` and 0.95; the XLSX extracts with `Laptop,5,999.99` in its text.
- R5 → the existing DOCX/XLSX/PPTX/ODT/ODS/ODP/EPUB fixture tests pass
  unchanged, and `omniparse --detect-only` over
  `test_data/document/sample.{docx,xlsx,pptx,odt,ods,odp,epub}` prints the
  same MIME types before and after Part 1.
- R6 → `ocr_config_error_test` asserts
  `matches!(try_shared_engine(), Err(OcrError::Config(m)) if m.contains(<path>))`.
- R7 → `grep -rn "process::exit" src | grep -v -e '^src/main.rs' -e '^src/cli/'`
  prints nothing.
- R8 → `ocr_config_error_test` asserts `Ok`, `ocr_status == "error"`,
  `ocr_applied == false`, and `ocr_error` contains the path.
- R9 → `ocr_config_error_test` calls `shared_engine()` (under
  `#[allow(deprecated)]`) inside `std::panic::catch_unwind` and asserts it
  panicked; `grep -n 'deprecated(since = "0.4.2"' src/ocr/mod.rs` matches
  above `shared_engine`.
- R10 → `cargo fmt --all --check` exits 0, locally and in the `fmt` CI job.
- R11 → `cargo clippy --all-targets --all-features -- -D warnings` exits 0;
  `grep -rn '#!\[allow(clippy' src tests examples` prints nothing; each
  `#[allow(clippy::` line added in the diff has a reason comment.
- R12 → test counts recorded before commit 1 equal those after commit 4, and
  `python3 -I scripts/compare_cli_json.py <old> <new> test_data` prints no
  differing files.
- R13a → `cargo build --no-default-features --all-targets` exits 0, locally
  and in CI.
- R13 → `.git-blame-ignore-revs` contains the reformat commit's full hash as
  it appears on `main`;
  `git blame` on a reformatted line skips it with
  `--ignore-revs-file .git-blame-ignore-revs`.
- R14 → `ci.yml` has the listed triggers and jobs; all jobs are green on the
  PR that introduces it.
- R15 → the local run with an empty cache and the network blocked passes,
  and no `ocrs-models` directory is created; the CI test logs show no model
  download.
- R16 → `scripts/make_legacy_fixtures.sh` regenerates the three files; the
  `file` command reports `Composite Document File V2` for each;
  `legacy_source.html` contains `naïve café — 東京`.
- R17 → `fixture_coverage_test::doc_fixture` asserts that the paragraphs and
  the UTF-16 string are present, that no char is in `\x00-\x08\x0B-\x1F`, the
  `title` value, and `legacy_parse_strategy == "structured"`.
- R18 → `fixture_coverage_test::ppt_fixture` asserts the three strings,
  `--- Slide 3 ---`, `slide_count == 3`, and `legacy_parse_strategy == "structured"`.
- R19 → `fixture_coverage_test::xls_fixture` asserts both rows and
  `sheet_count == 2`.
- R20 → `ppt.rs` and `doc.rs` unit tests feed a valid OLE2 container with a
  truncated stream or record and assert `legacy_parse_strategy == "byte_scan"`
  and the presence of `parser_note`. A `doc.rs` unit test with
  `nFib = 0x0065` (Word 6) asserts the same fallback.
- R21 → a `doc.rs` unit test with a FIB that has `fEncrypted` set asserts the
  exact error.
- R22 → `grep -n "create_sample_\(doc\|xls\|ppt\)" examples/create_phase3_fixtures.rs`
  prints nothing.

## Risks

- **LibreOffice output may not match the assumptions:**
  - The DOC writer may store all text in one UTF-16 piece, leaving the
    compressed path untested by the fixture.
  - The PPT writer may place text outside `SlideListWithText` (e.g. in
    per-slide `PPDrawing` shapes).

  Mitigation: the unit tests cover both piece encodings with hand-built
  buffers. For PPT, if `ppt_fixture` finds no text in `SlideListWithText`,
  extend the walker to collect text atoms inside each `Slide` (`0x03EE`)
  container, keyed by the slide's persist ID, and record this in the plan.
- **LibreOffice unavailable on the dev machine:** Part 4's fixtures are
  blocked until the user installs it or provides the files. Parts 1–3 don't
  depend on it, and Part 4's unit tests can land first.
- **Timing-based performance tests are flaky on shared CI runners.**
  `tests/performance_test.rs` asserts wall-clock limits in debug builds.
  Mitigation: if a CI run fails only on those asserts, run the CI test jobs
  with `--release`. Loosening or ignoring the tests needs a user decision and
  is not done silently.
- **The Current User / persist-directory walk in PPT is the most complex new
  code.** Mitigation: the last-`DocumentContainer` fallback, the
  hand-built-container unit tests, and the LibreOffice fixture, which has a
  single edit.
- **Clippy autofix mistakes:** `--fix` can change semantics, for example when
  collapsing `if let` chains with side effects. Mitigation: the R12 diff of
  test counts and JSON output, and reviewing the `--fix` commit diff before
  continuing.
- **Repo-wide reformat conflicts** with other open branches. Mitigation: land
  Part 3's reformat commit on its own, and note it in the PR so other
  branches rebase with `cargo fmt`.
- **`cfb` 0.17 API shape** (`CompoundFile::open` on a `Cursor<&[u8]>`).
  Mitigation: if borrowing doesn't work, copy the data into
  `Cursor<Vec<u8>>`. The cost is one copy per parse, bounded by
  `FileSizeLimits::DOC`.
- **ZIP routing behavior change:** a `.docx`-named plain archive now goes to
  the DOCX parser instead of erroring with the same message by accident.
  Callers detecting plain `.zip` files see success where they used to see an
  error. This is documented in `CHANGELOG.md` and `MIGRATION_v0.4.md`, and
  matches the user's decision.
