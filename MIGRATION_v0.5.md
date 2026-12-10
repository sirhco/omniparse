# Migrating to omniparse 0.5

0.5.0 is a small breaking release. Most users upgrade with a version bump
and no code changes: text extraction through `extract_from_path` /
`extract_from_bytes` and the CLI behave as in 0.4.5. Two things can need a
change.

## 1. OCR API callers: build images with `image` 0.25

The OCR API takes types from the `image` crate, which moved from 0.24 to
0.25 (to drop the vulnerable `nalgebra` 0.30 that `imageproc` 0.23 pulled
in). This affects code that calls, with the `ocr` or `ocr-ml` features:

- `ocr::OcrEngine::recognize` and `ocr::ml::MlOcrEngine::recognize`
  (`DynamicImage`),
- the `ocr::preprocess`, `ocr::features` and `ocr::color_seg` helpers
  (`GrayImage` / `DynamicImage`).

Bump your own `image` dependency to match:

```toml
# before
image = "0.24"
# after
image = "0.25"
```

`image::io::Reader` is now `image::ImageReader`; most other `image` APIs you
are likely to use with omniparse are unchanged.

## 2. `OMNIPARSE_OCR_ML` is gone

```bash
# before (deprecated since 0.3)
OMNIPARSE_OCR=1 OMNIPARSE_OCR_ML=1 omniparse scan.png
# after
OMNIPARSE_OCR=ml omniparse scan.png
```

The old variable is ignored, with a one-shot notice on stderr.

## Toolchain

Unchanged from 0.4.4/0.4.5: Rust 1.89 for every feature except `ocr-ml`,
which needs Rust 1.94.
