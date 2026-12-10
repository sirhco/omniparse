#!/usr/bin/env bash
# Regenerate the legacy Office fixtures from sources committed in this repo:
#   test_data/document/legacy_source.html -> sample.doc  (Word 97)
#   test_data/document/sample.odp         -> sample.ppt  (PowerPoint 97)
#   test_data/document/sample.ods         -> sample.xls  (Excel 97)
#
# Needs LibreOffice (macOS: `brew install --cask libreoffice`). The generated
# files are committed, so CI and contributors don't need LibreOffice to run
# the tests.
set -euo pipefail
cd "$(dirname "$0")/.."

SOFFICE="${SOFFICE:-$(command -v soffice || command -v libreoffice || true)}"
if [[ -z "$SOFFICE" && -x /Applications/LibreOffice.app/Contents/MacOS/soffice ]]; then
  SOFFICE=/Applications/LibreOffice.app/Contents/MacOS/soffice
fi
if [[ -z "$SOFFICE" ]]; then
  echo "LibreOffice (soffice) not found; set SOFFICE=/path/to/soffice" >&2
  exit 1
fi

OUT=test_data/document
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# Open the HTML in Writer (not Writer/Web, which can't export to Word 97).
"$SOFFICE" --headless --infilter="HTML (StarWriter)" \
  --convert-to "doc:MS Word 97" --outdir "$TMP" "$OUT/legacy_source.html"
"$SOFFICE" --headless --infilter="HTML (StarWriter)" \
  --convert-to "doc:MS Word 97" --outdir "$TMP" "$OUT/legacy_table_source.html"
"$SOFFICE" --headless --convert-to "ppt:MS PowerPoint 97" --outdir "$TMP" "$OUT/sample.odp"
"$SOFFICE" --headless --convert-to "xls:MS Excel 97" --outdir "$TMP" "$OUT/sample.ods"

mv "$TMP/legacy_source.doc" "$OUT/sample.doc"
mv "$TMP/legacy_table_source.doc" "$OUT/table.doc"
mv "$TMP/sample.ppt" "$OUT/sample.ppt"
mv "$TMP/sample.xls" "$OUT/sample.xls"
file "$OUT/sample.doc" "$OUT/table.doc" "$OUT/sample.ppt" "$OUT/sample.xls"
