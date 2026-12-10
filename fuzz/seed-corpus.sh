#!/usr/bin/env bash
# Seed each fuzz target's corpus from the committed fixtures in test_data/.
# Usage: fuzz/seed-corpus.sh   (run from anywhere; corpora live in fuzz/corpus/)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
td="$root/test_data"
corpus="$root/fuzz/corpus"

seed() { # target, then fixture globs relative to test_data/
    local target=$1; shift
    mkdir -p "$corpus/$target"
    for pattern in "$@"; do
        for f in $td/$pattern; do
            [ -f "$f" ] && cp "$f" "$corpus/$target/"
        done
    done
}

seed doc     document/*.doc
# Not test_data/document/sample.ppt: 442 KB of its 462 KB is a thumbnail in
# SummaryInformation, so mutations rarely reach the slide records. See
# fuzz/README.md for how the small copy was made.
mkdir -p "$corpus/ppt" && cp "$root"/fuzz/seeds/ppt/* "$corpus/ppt/"
seed msg     document/*.msg
seed eml     document/*.eml
seed xls     document/*.xls
seed ooxml   document/*.docx document/*.xlsx document/*.pptx
seed odf     document/*.odt document/*.ods document/*.odp document/*.epub
seed pdf     document/*.pdf ocr/*.pdf
seed rtf     text/*.rtf
seed text    text/*.html text/*.css text/*.csv text/*.json text/*.xml text/*.md text/*.txt image/*.svg
seed image   image/*.png image/*.jpg image/*.tiff image/*.webp ocr/*.png ocr/*.jpg
seed archive archive/*.zip archive/*.tar archive/*.gz audio/*.mp3
seed extract '*/*'
