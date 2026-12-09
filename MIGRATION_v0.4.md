# Migrating to omniparse 0.4.x

This covers upgrades **from 0.2.x or 0.3.x to 0.4.1 and later**. Items
marked **0.4.2+** do not apply to 0.4.1. From the next release on, the
minimum supported Rust version is **1.89** (0.4.x up to 0.4.3 needed 1.88),
because the security-fixed `calamine` and `zip` releases require it. Read it together with
[`MIGRATION_v0.3.0.md`](MIGRATION_v0.3.0.md), which covers the 0.2 → 0.3
changes (TIFF keys, PNG compressed text, MSRV 1.88, `<?xml` detection) and
still applies if you are coming from 0.2.x.

Most users upgrade with a version bump and no code changes. The items
below are the exceptions, ordered by how likely they are to bite.

## 1. Python bindings are not part of 0.3 or 0.4

The 0.2.1 release added PyO3 bindings (`python` feature, `cdylib` crate
type, the `python/` package and `pyproject.toml`). That work was published
from a side branch and was never merged into the line that became 0.3.0, so
**0.3.x and 0.4.x have no `python` feature and do not build a `cdylib`.**

```toml
# 0.2.1 — compiles
omniparse = { version = "0.2.1", features = ["python"] }

# 0.4.1 — error: package `omniparse` does not have feature `python`
omniparse = { version = "0.4.1", features = ["python"] }
```

If you depend on the Python module, stay on 0.2.1 for now. Rust callers who
never enabled `python` are unaffected.

## 2. `default-features = false` now removes formats

In 0.2.x the default feature set was empty, so `default-features = false`
changed nothing and PDF was always compiled in. Since 0.3 / 0.4.1 the
following are **default features**:

```
pdf, markdown, svg, webp, epub, mp3
```

Turning defaults off now removes all of them, and those MIME types return
`Error::UnsupportedFormat`. If you used `default-features = false` (for
example to keep `async` / `parallel` opt-in explicit), add back what you
need:

```toml
omniparse = { version = "0.4", default-features = false, features = ["pdf"] }
```

## 3. Previously failing inputs now succeed

These change what your error-handling paths see. None require code
changes, but tests that asserted an error may now fail.

| Input | 0.2.x | 0.4.x |
| --- | --- | --- |
| PDF with a damaged trailer/xref | `Err(ParseError("Failed to load PDF: ..."))` | `Ok`, with `pdf_parse_strategy` = `repaired_xref` / `raw_scan`, `pdf_parse_partial = true`, `pdf_parse_error` = original error |
| Any XML starting with `<?xml` | detected as `image/svg+xml` → `UnsupportedFormat` | `text/xml`, parsed |
| `.epub` | detected as DOCX → `Failed to find document.xml` | `application/epub+zip`, parsed |
| Plain `.zip` archive; XLSX/PPTX/ODT/ODS/ODP/EPUB over 8 KB | detected as DOCX → `Failed to find document.xml` | **0.4.2+**: parsed by the archive / matching document parser (0.4.1 still fails as in 0.2.x) |
| MP3, SVG, WebP, Markdown | `UnsupportedFormat` | parsed (`.md` files reach the Markdown parser by path only in **0.4.2+**; 0.4.1 extracts them as plain text, see section 4) |
| Plain text whose first line has a comma | detected as CSV → CSV parse error | **0.4.2+**: `text/plain`, parsed (section 4) |

PDFs that cannot be recovered still fail, but the message has a suffix
(`... Tried lenient fallback but recovered text was unreadable`). Match on
the `Error` variant, not the message text.

Check `pdf_parse_partial` if you need to tell a clean PDF parse from a
recovered one:

```rust
use omniparse::core::MetadataValue;

let result = omniparse::extract_from_path("doc.pdf")?;
let partial = matches!(
    result.metadata.get("pdf_parse_partial"),
    Some(MetadataValue::Boolean(true))
);
```

## 4. Detection: text files are refined by extension (0.4.2+)

Everything in this section is new in 0.4.2; 0.4.1 behaves like 0.3.x here.

When content sniffing can only say "UTF-8 text", detection now lets a
`text/*` file extension pick the specific type. In practice:

- `.md` / `.markdown` files reach the Markdown parser (title, heading,
  link and code-block metadata). Before, they were extracted as plain text.
- A single-column `.csv` (no comma on the first line) reaches the CSV
  parser instead of the plain-text one. The content is the same, but the
  metadata switches to `row_count` / `column_count` / `headers`, and
  `detection_confidence` reports extension-level confidence (0.4) instead
  of content-level confidence (0.7).

Non-text extensions never override a plain-text guess, so a `.json` file
containing prose still extracts as `text/plain`.

Content sniffing is also stricter about CSV. Text counts as CSV only if
its rows have a consistent number (two or more) of comma- or tab-separated
fields. Before, any multi-line text with a comma in its first line was sent
to the CSV parser and usually failed. That text, including `.txt` files and
extensionless prose, now extracts as `text/plain`. Real CSV is unaffected.

## 5. New metadata keys (additive)

Existing keys keep their meaning. Code that iterates over all metadata
fields will see extra entries:

- **PDF**: `pdf_version`, `encrypted`, `form_fields_count`,
  `annotations_count`, `attachments_count`, `pdf_parse_strategy`
  (+ `pdf_parse_partial` / `pdf_parse_error` on recovered files)
- **ZIP / TAR**: `contains_unsafe_paths`
- **HTML**: `og_*`, `twitter_*`, `canonical_url`, `http_equiv_*`,
  `viewport`, `robots`, `heading_hN_count`
- **CSS** (0.4.2+): `rule_count` / `selector_count` are now correct for
  stylesheets with more than one rule (they used to stop counting after
  the first), and `imports` now includes `@import url("...")` entries.
- **DOC / PPT** (0.4.2+): `legacy_parse_strategy` (`structured` when text
  came from the Word piece table / PowerPoint slide records, `byte_scan`
  when the parser fell back to scanning for printable text). `parser_note`
  is now only present on the `byte_scan` path; on `structured` results it
  is absent. On the `structured` path PPT `slide_count` is exact (it was
  an estimate).

## 6. CLI

All 0.2 flags are unchanged. New in 0.4.0: a `models` subcommand
(`omniparse models download|verify|...`) for the ML OCR model cache. As a
consequence, **a file literally named `models` must be passed as
`./models`**, or it will be read as the subcommand.

## 7. Changes between 0.3.x and 0.4.x only

Skip this section if you are coming from 0.2.x.

- **EPUB `rights` key removed** (0.4.1): the EPUB backend moved from the
  GPL-3.0 `epub` crate to Apache-2.0 `rbook`, which has no typed accessor
  for rights. All other EPUB keys are unchanged.
- **OCR environment variables** (0.4.0): `OMNIPARSE_OCR=1` plus
  `OMNIPARSE_OCR_ML=1` still works but prints a deprecation warning and will
  be removed in 0.5. Use `OMNIPARSE_OCR=classical` or `OMNIPARSE_OCR=ml`.
- **`pdf-extract` feature** (0.4.1, opt-in): adds a fourth PDF fallback
  tier for linearized / Identity-H PDFs. It is off by default.

## Upgrade checklist

1. Using `features = ["python"]`? Stay on 0.2.1 (section 1).
2. Using `default-features = false`? Add `features = ["pdf", ...]` back
   (section 2).
3. Tests that expect PDF, XML, EPUB, ZIP or CSV errors? Re-check them
   (section 3; the ZIP and CSV rows need 0.4.2+).
4. Matching on error message strings? Match `Error` variants instead.
5. Then follow the checklist in `MIGRATION_v0.3.0.md` if you're coming
   from 0.2.x.
