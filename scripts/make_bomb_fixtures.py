#!/usr/bin/env python3
"""Write decompression-bomb fixtures for tests/memory_limit_test.rs. Each is
about 280 KB and holds 280 MiB that deflates about 1000:1.

- test_data/document/zip_bomb.docx: the bomb is word/document.xml, which the
  DOCX parser reads.
- test_data/document/zip_bomb_content_types.docx: the bomb is
  [Content_Types].xml, which type detection reads to tell DOCX/XLSX/PPTX apart.
- test_data/document/pdf_bomb.pdf: a one-page PDF whose FlateDecode content
  stream is the bomb, which every PDF tier would inflate to extract text.

Run from the repository root:
    python3 scripts/make_bomb_fixtures.py
"""
import zipfile
import zlib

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


def pdf_with_content(content):
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R"
        b" /Resources << /Font << /F1 5 0 R >> >> >>",
        b"<< /Length %d /Filter /FlateDecode >>\nstream\n" % len(content)
        + content + b"\nendstream",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    out = b"%PDF-1.4\n"
    offsets = []
    for number, body in enumerate(objects, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % number + body + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    out += b"".join(b"%010d 00000 n \n" % offset for offset in offsets)
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, xref)
    return out


compressor = zlib.compressobj(9)
content = compressor.compress(b"BT /F1 12 Tf 72 720 Td (")
chunk = b"a" * (1024 * 1024)
for _ in range(BOMB_BYTES // len(chunk)):
    content += compressor.compress(chunk)
content += compressor.compress(b") Tj ET") + compressor.flush()
with open("test_data/document/pdf_bomb.pdf", "wb") as f:
    f.write(pdf_with_content(content))
