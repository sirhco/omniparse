//! Write two Outlook messages laid out as [MS-OXMSG] describes: MAPI
//! properties in an OLE2 container.
//!
//! - `test_data/document/sample.msg`: plain-text and HTML bodies, two
//!   recipients and an attachment.
//! - `test_data/document/sample_rtf_body.msg`: only a compressed RTF body,
//!   as some Outlook versions save it.
//!
//! Run from the repository root:
//!
//! ```sh
//! cargo run --example create_msg_fixture
//! ```

use std::io::{Cursor, Write};

const PT_LONG: u16 = 0x0003;
const PT_UNICODE: u16 = 0x001F;
const PT_SYSTIME: u16 = 0x0040;
const PT_BINARY: u16 = 0x0102;

enum Value<'a> {
    Unicode(&'a str),
    Binary(&'a [u8]),
    Long(u32),
    Time(u64),
}

/// FILETIME ticks for 2026-12-01T10:00:00Z and 10:00:05Z.
const SENT: u64 = 134_405_928_000_000_000;
const RECEIVED: u64 = SENT + 50_000_000;

/// This RTF, compressed with LZFu ([MS-OXRTFCP]) as `PidTagRtfCompressed`
/// holds it:
///
/// ```text
/// {\rtf1\ansi\ansicpg1252\fromtext \deff0{\fonttbl{\f0\fswiss Arial;}}\uc1\pard\plain\f0\fs20 Hi Bob,\par\par The Q4 report is attached \endash  revenue grew 12% over Q3.\par The caf\'e9 r\u233?sum\u233? is in the Q4 folder\rquote s notes.\par\par Alice\par}
/// ```
///
/// Generated with the test compressor in
/// `src/parsers/document/compressed_rtf.rs`; `tests/fixture_coverage_test.rs`
/// checks the text it decodes to.
const RTF_BODY_COMPRESSED: &[u8] = &[
    0xc7, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x4c, 0x5a, 0x46, 0x75, 0x00, 0x00, 0x00, 0x00,
    0x03, 0x00, 0x0a, 0x00, 0x72, 0x63, 0x70, 0x67, 0x31, 0x32, 0x35, 0xe2, 0x32, 0x03, 0x43, 0x74,
    0x65, 0x78, 0x05, 0x41, 0x01, 0x03, 0x01, 0xf7, 0xaf, 0x02, 0xa4, 0x03, 0xe4, 0x07, 0x13, 0x02,
    0x80, 0x7d, 0x0c, 0x60, 0x63, 0x00, 0x50, 0x01, 0x0b, 0x0f, 0x30, 0x20, 0x48, 0x69, 0x20, 0x42,
    0x6f, 0x0c, 0x62, 0x2c, 0x0a, 0xa2, 0x0a, 0xa3, 0x54, 0x68, 0x65, 0x20, 0xa8, 0x51, 0x34, 0x20,
    0x09, 0x70, 0x70, 0x09, 0x11, 0x20, 0x04, 0x00, 0xdc, 0x20, 0x61, 0x02, 0x40, 0x00, 0xd0, 0x13,
    0xc0, 0x64, 0x03, 0x30, 0x09, 0xf0, 0xa0, 0x64, 0x61, 0x73, 0x68, 0x20, 0x14, 0x11, 0x76, 0x09,
    0xf0, 0x1d, 0x0a, 0x50, 0x20, 0x09, 0xc1, 0x07, 0xe0, 0x0e, 0x20, 0x25, 0x20, 0x6f, 0x23, 0x16,
    0x00, 0x05, 0xc0, 0x51, 0x33, 0x2e, 0x13, 0x67, 0x63, 0x61, 0x60, 0x66, 0x5c, 0x27, 0x65, 0x39,
    0x14, 0x10, 0x0c, 0x60, 0x32, 0xc0, 0x33, 0x33, 0x3f, 0x73, 0x75, 0x6d, 0x18, 0x94, 0x14, 0x82,
    0xd9, 0x0b, 0x80, 0x20, 0x74, 0x13, 0xc4, 0x02, 0x10, 0x6c, 0x04, 0x81, 0x00, 0x10, 0xa8, 0x71,
    0x75, 0x6f, 0x0e, 0xb0, 0x20, 0x04, 0x20, 0x6e, 0x1b, 0x01, 0xa6, 0x73, 0x17, 0x63, 0x0a, 0xa3,
    0x41, 0x6c, 0x0d, 0xe0, 0x65, 0x0a, 0xa2, 0x02, 0x7d, 0x1c, 0xf0,
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    write_full_message()?;
    write_rtf_body_message()?;
    Ok(())
}

/// The message with plain-text and HTML bodies, recipients and an attachment.
fn write_full_message() -> Result<(), Box<dyn std::error::Error>> {
    let mut cf = cfb::CompoundFile::create(Cursor::new(Vec::new()))?;

    // The named-property mapping storage every message carries; empty here.
    cf.create_storage("/__nameid_version1.0")?;
    for stream in ["00020102", "00030102", "00040102"] {
        cf.create_stream(format!("/__nameid_version1.0/__substg1.0_{stream}"))?;
    }

    // The message: a 32-byte properties header holding the next recipient
    // and attachment ids and their counts.
    let mut header = vec![0u8; 8];
    for count in [2u32, 1, 2, 1] {
        header.extend(count.to_le_bytes());
    }
    header.extend([0u8; 8]);
    write_object(
        &mut cf,
        "",
        header,
        &[
            (0x001A, Value::Unicode("IPM.Note")),
            (0x0037, Value::Unicode("Quarterly report – Q4 ✓")),
            (0x0C1A, Value::Unicode("Alice Example")),
            (0x5D01, Value::Unicode("alice@example.com")),
            (0x0E04, Value::Unicode("Bob Example")),
            (0x0E03, Value::Unicode("Carol Example")),
            (
                0x1000,
                Value::Unicode(
                    "Hi Bob,\r\n\r\nThe Q4 report is attached. Revenue grew 12% over Q3.\r\n\r\nAlice\r\n",
                ),
            ),
            (
                0x1013,
                Value::Binary(
                    b"<html><body><p>Hi Bob,</p><p>The Q4 report is attached. \
                      Revenue grew 12% over Q3.</p><p>Alice</p></body></html>",
                ),
            ),
            (0x1035, Value::Unicode("<q4-report@example.com>")),
            (0x0039, Value::Time(SENT)),
            (0x0E06, Value::Time(RECEIVED)),
            (0x3007, Value::Time(SENT)),
            (0x3008, Value::Time(RECEIVED)),
            (0x3FFD, Value::Long(65001)),
        ],
    )?;

    for (index, kind, name, email) in [
        (0, 1, "Bob Example", "bob@example.com"),
        (1, 2, "Carol Example", "carol@example.com"),
    ] {
        let path = format!("/__recip_version1.0_#{index:08X}");
        cf.create_storage(&path)?;
        write_object(
            &mut cf,
            &path,
            vec![0u8; 8],
            &[
                (0x0C15, Value::Long(kind)),
                (0x3001, Value::Unicode(name)),
                (0x39FE, Value::Unicode(email)),
                (0x3003, Value::Unicode(email)),
            ],
        )?;
    }

    let path = "/__attach_version1.0_#00000000";
    cf.create_storage(path)?;
    write_object(
        &mut cf,
        path,
        vec![0u8; 8],
        &[
            (0x3707, Value::Unicode("q4-report.csv")),
            (0x3704, Value::Unicode("Q4-REP~1.CSV")),
            (0x3705, Value::Long(1)),
            (0x3701, Value::Binary(b"quarter,revenue\nQ3,100\nQ4,112\n")),
        ],
    )?;

    finish(cf, "test_data/document/sample.msg")
}

/// A message whose only body is compressed RTF.
fn write_rtf_body_message() -> Result<(), Box<dyn std::error::Error>> {
    let mut cf = cfb::CompoundFile::create(Cursor::new(Vec::new()))?;
    cf.create_storage("/__nameid_version1.0")?;
    for stream in ["00020102", "00030102", "00040102"] {
        cf.create_stream(format!("/__nameid_version1.0/__substg1.0_{stream}"))?;
    }
    // No recipients or attachments: every id and count is zero.
    write_object(
        &mut cf,
        "",
        vec![0u8; 32],
        &[
            (0x001A, Value::Unicode("IPM.Note")),
            (0x0037, Value::Unicode("Q4 report (RTF body)")),
            (0x0C1A, Value::Unicode("Alice Example")),
            (0x5D01, Value::Unicode("alice@example.com")),
            (0x0E04, Value::Unicode("Bob Example")),
            (0x1009, Value::Binary(RTF_BODY_COMPRESSED)),
            (0x0039, Value::Time(SENT)),
            (0x3FFD, Value::Long(1252)),
        ],
    )?;
    finish(cf, "test_data/document/sample_rtf_body.msg")
}

/// Pin the storage times and write the container to `path`.
fn finish(
    mut cf: cfb::CompoundFile<Cursor<Vec<u8>>>,
    path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    // Storages are stamped with the current time when created; pin them so
    // the output is the same on every run.
    let fixed_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_119_200);
    let storages: Vec<_> = cf
        .walk()
        .filter(|e| e.is_storage() && !e.is_root())
        .map(|e| e.path().to_path_buf())
        .collect();
    for storage in storages {
        cf.set_created_time(&storage, fixed_time)?;
        cf.set_modified_time(&storage, fixed_time)?;
    }

    cf.flush()?;
    let bytes = cf.into_inner().into_inner();
    std::fs::write(path, &bytes)?;
    println!("Wrote {path} ({} bytes)", bytes.len());
    Ok(())
}

/// Write one storage's properties: variable-length values as
/// `__substg1.0_IIIITTTT` streams, and a 16-byte entry for every property
/// in its `__properties_version1.0` stream after `header`.
fn write_object<F: std::io::Read + std::io::Write + std::io::Seek>(
    cf: &mut cfb::CompoundFile<F>,
    path: &str,
    mut properties: Vec<u8>,
    values: &[(u16, Value<'_>)],
) -> std::io::Result<()> {
    for (pid, value) in values {
        let (ty, stream, fixed) = match value {
            Value::Unicode(s) => {
                let bytes: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
                // The size entry counts the terminating NUL.
                let size = bytes.len() as u64 + 2;
                (PT_UNICODE, Some(bytes), size)
            }
            Value::Binary(b) => (PT_BINARY, Some(b.to_vec()), b.len() as u64),
            Value::Long(v) => (PT_LONG, None, u64::from(*v)),
            Value::Time(t) => (PT_SYSTIME, None, *t),
        };
        properties.extend(ty.to_le_bytes());
        properties.extend(pid.to_le_bytes());
        properties.extend(6u32.to_le_bytes()); // readable | writable
        properties.extend(fixed.to_le_bytes());
        if let Some(bytes) = stream {
            cf.create_stream(format!("{path}/__substg1.0_{pid:04X}{ty:04X}"))?
                .write_all(&bytes)?;
        }
    }
    cf.create_stream(format!("{path}/__properties_version1.0"))?
        .write_all(&properties)
}
