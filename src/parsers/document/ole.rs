//! Shared helpers for the legacy Office (OLE2 / Compound File Binary)
//! parsers: container access, bounded little-endian reads, cp1252 / UTF-16
//! decoding, and the `\x05SummaryInformation` property set.

use crate::core::{Error, MetadataValue, Result};
use cfb::CompoundFile;
use std::io::{Cursor, Read};

/// An OLE2 container borrowed from the input bytes.
pub(crate) type Ole<'a> = CompoundFile<Cursor<&'a [u8]>>;

/// Open `data` as an OLE2 container.
pub(crate) fn open(data: &[u8]) -> Result<Ole<'_>> {
    CompoundFile::open(Cursor::new(data))
        .map_err(|e| Error::CorruptedFile(format!("invalid OLE2 container: {e}")))
}

/// Read a whole stream from the container root, or `None` if it is missing
/// or unreadable.
pub(crate) fn read_stream(cf: &mut Ole<'_>, name: &str) -> Option<Vec<u8>> {
    let mut stream = cf.open_stream(name).ok()?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// Little-endian `u16` at `off`, or `None` if out of bounds.
pub(crate) fn read_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

/// Little-endian `u32` at `off`, or `None` if out of bounds.
pub(crate) fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Windows-1252 for 0x80..=0x9F; every other byte maps to the same code point
/// (Latin-1). Undefined slots (0x81, 0x8D, 0x8F, 0x90, 0x9D) map to the C1
/// control with the same value, as Windows does.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// Decode Windows-1252 bytes.
pub(crate) fn decode_cp1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0x80..=0x9F => CP1252_HIGH[usize::from(b - 0x80)],
            _ => char::from(b),
        })
        .collect()
}

/// Decode UTF-16LE bytes (a trailing odd byte is ignored; unpaired
/// surrogates become U+FFFD).
pub(crate) fn decode_utf16le(bytes: &[u8]) -> String {
    let (pairs, _odd) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    String::from_utf16_lossy(&units)
}

const VT_I2: u16 = 0x0002;
const VT_LPSTR: u16 = 0x001E;
const VT_LPWSTR: u16 = 0x001F;
const VT_FILETIME: u16 = 0x0040;

/// Title, subject, author and creation date from the container's
/// `\x05SummaryInformation` stream. Missing or malformed data yields an
/// empty list; it never fails the parse.
pub(crate) fn summary_info(cf: &mut Ole<'_>) -> Vec<(String, MetadataValue)> {
    read_stream(cf, "\u{5}SummaryInformation")
        .map(|stream| parse_summary_info(&stream))
        .unwrap_or_default()
}

/// Parse a SummaryInformation property-set stream (MS-OLEPS).
pub(crate) fn parse_summary_info(stream: &[u8]) -> Vec<(String, MetadataValue)> {
    let mut out = Vec::new();
    if read_u16(stream, 0) != Some(0xFFFE) {
        return out;
    }
    let Some(set) = read_u32(stream, 44).map(|o| o as usize) else {
        return out;
    };
    let Some(count) = read_u32(stream, set.saturating_add(4)) else {
        return out;
    };

    let mut props = Vec::new();
    for i in 0..count.min(1024) as usize {
        let entry = set + 8 + i * 8;
        let (Some(id), Some(off)) = (read_u32(stream, entry), read_u32(stream, entry + 4)) else {
            break;
        };
        props.push((id, set.saturating_add(off as usize)));
    }

    // PID 1 (VT_I2) is the code page used by VT_LPSTR values.
    let code_page = props
        .iter()
        .find(|(id, _)| *id == 1)
        .and_then(|&(_, at)| match read_u16(stream, at) {
            Some(VT_I2) => read_u16(stream, at + 4),
            _ => None,
        })
        .unwrap_or(1252);

    for (id, at) in props {
        let key = match id {
            2 => "title",
            3 => "subject",
            4 => "author",
            12 => "creation_date",
            _ => continue,
        };
        if let Some(value) = read_property(stream, at, code_page) {
            out.push((key.to_string(), MetadataValue::Text(value)));
        }
    }
    out
}

fn read_property(stream: &[u8], at: usize, code_page: u16) -> Option<String> {
    let body = at.checked_add(4)?;
    let text = match read_u16(stream, at)? {
        VT_LPSTR => {
            let len = read_u32(stream, body)? as usize;
            let raw = stream.get(body + 4..(body + 4).checked_add(len)?)?;
            match code_page {
                1200 => decode_utf16le(raw),
                65001 => String::from_utf8_lossy(raw).into_owned(),
                _ => decode_cp1252(raw),
            }
        }
        VT_LPWSTR => {
            let chars = read_u32(stream, body)? as usize;
            decode_utf16le(stream.get(body + 4..(body + 4).checked_add(chars.checked_mul(2)?)?)?)
        }
        VT_FILETIME => {
            let low = u64::from(read_u32(stream, body)?);
            let high = u64::from(read_u32(stream, body + 4)?);
            return filetime_to_iso((high << 32) | low);
        }
        _ => return None,
    };
    let text = text.trim_end_matches('\0').trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// FILETIME (100 ns ticks since 1601-01-01 UTC) as `YYYY-MM-DDTHH:MM:SSZ`.
fn filetime_to_iso(ticks: u64) -> Option<String> {
    filetime_to_timestamp(ticks).map(|ts| ts.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
}

/// FILETIME (100 ns ticks since 1601-01-01 UTC) as a timestamp, to the
/// second. Zero (unset) and values outside jiff's range give `None`.
pub(crate) fn filetime_to_timestamp(ticks: u64) -> Option<jiff::Timestamp> {
    const SECS_1601_TO_1970: i64 = 11_644_473_600;
    if ticks == 0 {
        return None;
    }
    let secs = i64::try_from(ticks / 10_000_000).ok()? - SECS_1601_TO_1970;
    jiff::Timestamp::from_second(secs).ok()
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::io::{Cursor, Write};

    /// Build an in-memory OLE2 container holding the given streams.
    pub(crate) fn build_container(streams: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cf =
            cfb::CompoundFile::create(Cursor::new(Vec::new())).expect("create OLE2 container");
        for (name, bytes) in streams {
            let mut stream = cf.create_stream(name).expect("create stream");
            stream.write_all(bytes).expect("write stream");
        }
        cf.flush().expect("flush container");
        cf.into_inner().into_inner()
    }

    pub(crate) fn prop_i2(v: u16) -> Vec<u8> {
        let mut out = vec![0x02, 0, 0, 0];
        out.extend(v.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    /// VT_LPSTR: byte count (including the terminating NUL), bytes, padding.
    pub(crate) fn prop_lpstr(bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![0x1E, 0, 0, 0];
        out.extend(((bytes.len() + 1) as u32).to_le_bytes());
        out.extend(bytes);
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    /// VT_LPWSTR: character count (including NUL), UTF-16LE, padding.
    pub(crate) fn prop_lpwstr(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let mut out = vec![0x1F, 0, 0, 0];
        out.extend((units.len() as u32).to_le_bytes());
        out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    pub(crate) fn prop_filetime(ticks: u64) -> Vec<u8> {
        let mut out = vec![0x40, 0, 0, 0];
        out.extend(ticks.to_le_bytes());
        out
    }

    /// A property-set stream (MS-OLEPS) with one property set at offset 48.
    pub(crate) fn property_set_stream(props: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let header_len = 8 + props.len() * 8;
        let mut offsets = Vec::new();
        let mut body: Vec<u8> = Vec::new();
        for (id, value) in props {
            offsets.push((*id, (header_len + body.len()) as u32));
            body.extend(value);
        }
        let mut set = Vec::new();
        set.extend(((header_len + body.len()) as u32).to_le_bytes());
        set.extend((props.len() as u32).to_le_bytes());
        for (id, off) in offsets {
            set.extend(id.to_le_bytes());
            set.extend(off.to_le_bytes());
        }
        set.extend(body);

        let mut stream = Vec::new();
        stream.extend(0xFFFEu16.to_le_bytes()); // byte order
        stream.extend(0u16.to_le_bytes()); // version
        stream.extend(0u32.to_le_bytes()); // system identifier
        stream.extend([0u8; 16]); // CLSID
        stream.extend(1u32.to_le_bytes()); // one property set
        stream.extend([0u8; 16]); // FMTID
        stream.extend(48u32.to_le_bytes()); // offset of the set
        stream.extend(set);
        stream
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;
    use super::*;

    // 2024-01-15T10:30:00Z as a FILETIME (100 ns ticks since 1601-01-01).
    const TICKS_2024_01_15_1030: u64 = 133_497_882_000_000_000;

    fn summary_props() -> Vec<(u32, Vec<u8>)> {
        vec![
            (1, prop_i2(1252)),
            (2, prop_lpstr(b"Legacy Title")),
            (3, prop_lpstr(b"Quote \x93test\x94")),
            (4, prop_lpwstr("Ad\u{e5} L\u{f6}velace")),
            (12, prop_filetime(TICKS_2024_01_15_1030)),
            (19, prop_i2(0)), // unrelated property, ignored
        ]
    }

    fn get<'a>(props: &'a [(String, MetadataValue)], key: &str) -> Option<&'a MetadataValue> {
        props.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    #[test]
    fn parses_summary_information_properties() {
        let props = parse_summary_info(&property_set_stream(&summary_props()));
        assert_eq!(
            get(&props, "title"),
            Some(&MetadataValue::Text("Legacy Title".into()))
        );
        assert_eq!(
            get(&props, "subject"),
            Some(&MetadataValue::Text("Quote \u{201C}test\u{201D}".into()))
        );
        assert_eq!(
            get(&props, "author"),
            Some(&MetadataValue::Text("Ad\u{e5} L\u{f6}velace".into()))
        );
        assert_eq!(
            get(&props, "creation_date"),
            Some(&MetadataValue::Text("2024-01-15T10:30:00Z".into()))
        );
        assert_eq!(props.len(), 4);
    }

    #[test]
    fn utf8_code_page_decodes_lpstr_as_utf8() {
        let props = parse_summary_info(&property_set_stream(&[
            (1, prop_i2(65001)),
            (2, prop_lpstr("Caf\u{e9} \u{6771}\u{4eac}".as_bytes())),
        ]));
        assert_eq!(
            get(&props, "title"),
            Some(&MetadataValue::Text("Caf\u{e9} \u{6771}\u{4eac}".into()))
        );
    }

    #[test]
    fn malformed_property_sets_yield_nothing() {
        assert!(parse_summary_info(b"").is_empty());
        assert!(parse_summary_info(&[0u8; 64]).is_empty());
        let mut truncated = property_set_stream(&summary_props());
        truncated.truncate(60);
        assert!(parse_summary_info(&truncated).is_empty());
    }

    #[test]
    fn reads_streams_and_summary_from_a_container() {
        let summary = property_set_stream(&summary_props());
        let data = build_container(&[
            ("\u{5}SummaryInformation", &summary),
            ("WordDocument", b"word bytes"),
        ]);
        let mut cf = open(&data).unwrap();
        assert_eq!(
            read_stream(&mut cf, "WordDocument").as_deref(),
            Some(&b"word bytes"[..])
        );
        assert!(read_stream(&mut cf, "Missing").is_none());
        let props = summary_info(&mut cf);
        assert_eq!(
            get(&props, "title"),
            Some(&MetadataValue::Text("Legacy Title".into()))
        );
    }

    #[test]
    fn open_rejects_non_ole_data() {
        assert!(matches!(
            open(b"not an OLE2 file at all"),
            Err(Error::CorruptedFile(_))
        ));
    }

    #[test]
    fn decoders_and_bounded_reads() {
        assert_eq!(
            decode_cp1252(b"a\x80b\x96c\xe9"),
            "a\u{20AC}b\u{2013}c\u{e9}"
        );
        assert_eq!(decode_utf16le(&[0x41, 0, 0x6C, 0x67]), "A\u{676C}");
        assert_eq!(read_u16(&[1, 2, 3], 1), Some(0x0302));
        assert_eq!(read_u16(&[1, 2, 3], 2), None);
        assert_eq!(read_u32(&[1, 0, 0, 0], 0), Some(1));
        assert_eq!(read_u32(&[1, 0, 0], 0), None);
        assert_eq!(read_u32(&[], usize::MAX), None);
    }

    #[test]
    fn summary_info_from_real_doc_fixture() {
        let data = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/test_data/document/sample.doc"
        ))
        .expect("run scripts/make_legacy_fixtures.sh first");
        let mut cf = open(&data).unwrap();
        let props = summary_info(&mut cf);
        assert_eq!(
            get(&props, "title"),
            Some(&MetadataValue::Text("Legacy Word Fixture".into()))
        );
    }
}
