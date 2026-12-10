//! Write `test_data/document/sample.msg`, an Outlook message laid out as
//! [MS-OXMSG] describes: MAPI properties in an OLE2 container. Run from the
//! repository root:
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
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
    std::fs::write("test_data/document/sample.msg", &bytes)?;
    println!(
        "Wrote test_data/document/sample.msg ({} bytes)",
        bytes.len()
    );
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
