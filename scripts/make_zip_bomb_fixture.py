#!/usr/bin/env python3
"""Write two "zip bomb" DOCX fixtures for tests/memory_limit_test.rs: each is
about 280 KB and declares a part of 280 MiB that deflates about 1000:1.

- test_data/document/zip_bomb.docx: the bomb is word/document.xml, which the
  DOCX parser reads.
- test_data/document/zip_bomb_content_types.docx: the bomb is
  [Content_Types].xml, which type detection reads to tell DOCX/XLSX/PPTX apart.

Run from the repository root:
    python3 scripts/make_zip_bomb_fixture.py
"""
import zipfile

BOMB_BYTES = 280 * 1024 * 1024
DOCX_TYPE = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"
CONTENT_TYPES = (
    '<?xml version="1.0" encoding="UTF-8"?>'
    '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
    '<Default Extension="xml" ContentType="application/xml"/>'
    f'<Override PartName="/word/document.xml" ContentType="{DOCX_TYPE}"/>'
    '</Types>'
)
DOCUMENT_HEAD = (
    '<?xml version="1.0" encoding="UTF-8"?>'
    '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
    '<w:body><w:p><w:r><w:t>'
)
DOCUMENT_TAIL = '</w:t></w:r></w:p></w:body></w:document>'


def write_bomb(z, name, head, filler, tail):
    """Stream head + BOMB_BYTES of `filler` + tail into a deflated entry."""
    info = zipfile.ZipInfo(name)
    info.compress_type = zipfile.ZIP_DEFLATED
    with z.open(info, "w") as part:
        part.write(head.encode())
        chunk = filler * (1024 * 1024)
        for _ in range(BOMB_BYTES // len(chunk)):
            part.write(chunk)
        part.write(tail.encode())


def zip_file(path):
    return zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=9)


with zip_file("test_data/document/zip_bomb.docx") as z:
    z.writestr("[Content_Types].xml", CONTENT_TYPES)
    write_bomb(z, "word/document.xml", DOCUMENT_HEAD, b"a", DOCUMENT_TAIL)

with zip_file("test_data/document/zip_bomb_content_types.docx") as z:
    # The DOCX type comes first, then a long run of whitespace.
    write_bomb(z, "[Content_Types].xml", CONTENT_TYPES[:-len("</Types>")], b" ", "</Types>")
    z.writestr("word/document.xml", DOCUMENT_HEAD + "hello" + DOCUMENT_TAIL)
