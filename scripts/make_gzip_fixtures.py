#!/usr/bin/env python3
"""Write the gzip fixtures in test_data/archive/. Run from the repository root:
    python3 scripts/make_gzip_fixtures.py

- sample.tar.gz: test_data/archive/sample.tar, gzipped.
- sample.csv.gz: test_data/text/sample.csv, gzipped; the header keeps the
  name "sample.csv", which tells the parser it is CSV rather than plain text.
- gzip_bomb.gz: 280 MiB of zeros that compress to about 280 KB, for
  tests/memory_limit_test.rs.
"""
import gzip

def write(path, name, data):
    # mtime=0 keeps the output byte-identical between runs.
    with open(path, "wb") as raw, gzip.GzipFile(name, "wb", 9, raw, mtime=0) as gz:
        gz.write(data)

with open("test_data/archive/sample.tar", "rb") as f:
    write("test_data/archive/sample.tar.gz", "sample.tar", f.read())
with open("test_data/text/sample.csv", "rb") as f:
    write("test_data/archive/sample.csv.gz", "sample.csv", f.read())

with open("test_data/archive/gzip_bomb.gz", "wb") as raw, \
        gzip.GzipFile("bomb.txt", "wb", 9, raw, mtime=0) as gz:
    chunk = bytes(1024 * 1024)
    for _ in range(280):
        gz.write(chunk)
