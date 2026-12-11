//! Outlook MSG (`.msg`): a message saved from Outlook. It is an OLE2
//! container whose streams hold MAPI properties ([MS-OXMSG]):
//!
//! - `__substg1.0_IIIITTTT` holds the value of property `IIII` with type
//!   `TTTT` when that value has a variable length (strings, binary).
//! - `__properties_version1.0` holds the fixed-length values (dates,
//!   numbers) as 16-byte entries after a header.
//! - Each recipient and attachment is a storage
//!   (`__recip_version1.0_#NNNNNNNN`, `__attach_version1.0_#NNNNNNNN`) laid
//!   out the same way.
//!
//! [MS-OXMSG]: https://learn.microsoft.com/openspecs/exchange_server_protocols/ms-oxmsg

use std::collections::HashMap;
use std::io::Read;

use crate::core::{Content, Error, ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::parsers::text::{HtmlParser, RtfParser};
use crate::utils::security::{FileSizeLimits, validate_file_size};

use super::compressed_rtf;
use super::mail::{self, MAX_MSG_LISTED_ITEMS, Message};
use super::ole::{self, Ole};

const PT_LONG: u16 = 0x0003;
const PT_STRING8: u16 = 0x001E;
const PT_UNICODE: u16 = 0x001F;
const PT_SYSTIME: u16 = 0x0040;
const PT_OBJECT: u16 = 0x000D;
const PT_BINARY: u16 = 0x0102;

const PID_MESSAGE_CLASS: u16 = 0x001A;
const PID_SUBJECT: u16 = 0x0037;
const PID_CLIENT_SUBMIT_TIME: u16 = 0x0039;
const PID_RECIPIENT_TYPE: u16 = 0x0C15;
const PID_SENDER_NAME: u16 = 0x0C1A;
const PID_SENDER_EMAIL_ADDRESS: u16 = 0x0C1F;
const PID_DISPLAY_BCC: u16 = 0x0E02;
const PID_DISPLAY_CC: u16 = 0x0E03;
const PID_DISPLAY_TO: u16 = 0x0E04;
const PID_MESSAGE_DELIVERY_TIME: u16 = 0x0E06;
const PID_BODY: u16 = 0x1000;
const PID_RTF_COMPRESSED: u16 = 0x1009;
const PID_BODY_HTML: u16 = 0x1013;
const PID_INTERNET_MESSAGE_ID: u16 = 0x1035;
const PID_DISPLAY_NAME: u16 = 0x3001;
const PID_EMAIL_ADDRESS: u16 = 0x3003;
const PID_CREATION_TIME: u16 = 0x3007;
const PID_LAST_MODIFICATION_TIME: u16 = 0x3008;
const PID_ATTACH_DATA: u16 = 0x3701;
const PID_ATTACH_FILENAME: u16 = 0x3704;
const PID_ATTACH_LONG_FILENAME: u16 = 0x3707;
const PID_SMTP_ADDRESS: u16 = 0x39FE;
const PID_INTERNET_CPID: u16 = 0x3FDE;
const PID_MESSAGE_CODEPAGE: u16 = 0x3FFD;
const PID_SENDER_SMTP_ADDRESS: u16 = 0x5D01;

const PROPERTIES_STREAM: &str = "__properties_version1.0";
const RECIPIENT_PREFIX: &str = "__recip_version1.0_#";
const ATTACHMENT_PREFIX: &str = "__attach_version1.0_#";

/// The `__properties_version1.0` header is 32 bytes for the message itself
/// and 8 bytes for a recipient or attachment.
const MESSAGE_PROPERTIES_HEADER: usize = 32;
const SUB_OBJECT_PROPERTIES_HEADER: usize = 8;

/// Most bytes read from any one property stream other than the body. Streams
/// can share sectors, so this bounds the work a crafted file can cause.
const MAX_STRING_PROPERTY_BYTES: u64 = 1024 * 1024;

/// Parser for Outlook messages (`.msg`)
pub struct MsgParser;

impl Parser for MsgParser {
    fn name(&self) -> &str {
        "MsgParser"
    }

    fn supported_types(&self) -> &[&str] {
        &["application/vnd.ms-outlook"]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        validate_file_size(data, FileSizeLimits::MSG, "MSG")?;
        let mut cf = ole::open(data)?;
        let Some(properties) = read_capped(&mut cf, &format!("/{PROPERTIES_STREAM}"), data.len())
        else {
            return Err(Error::CorruptedFile(format!(
                "not an Outlook message: the OLE2 container has no {PROPERTIES_STREAM} stream"
            )));
        };
        let fixed = fixed_properties(&properties, MESSAGE_PROPERTIES_HEADER);
        // PT_STRING8 values are in the message's code page; the internet
        // code page is the fallback Outlook uses for received mail.
        let code_page = [PID_MESSAGE_CODEPAGE, PID_INTERNET_CPID]
            .iter()
            .find_map(|pid| match fixed.get(pid) {
                Some(&(PT_LONG, value)) => u16::try_from(value).ok(),
                _ => None,
            })
            .unwrap_or(1252);
        let mut props = Properties {
            cf: &mut cf,
            code_page,
        };

        let subject = props.string("", PID_SUBJECT);
        let from = address(
            props.string("", PID_SENDER_NAME),
            props
                .string("", PID_SENDER_SMTP_ADDRESS)
                .or_else(|| props.string("", PID_SENDER_EMAIL_ADDRESS)),
        );
        let recipients = props.recipients();
        let attachments = props.attachments();
        let (body, body_format) = props.body(data.len())?;

        let mut to = recipients_of_type(&recipients, 1);
        let mut cc = recipients_of_type(&recipients, 2);
        let mut bcc = recipients_of_type(&recipients, 3);
        if recipients.is_empty() {
            // No recipient storages: fall back to the display strings, which
            // hold names only ("Bob; Carol").
            to = props.string("", PID_DISPLAY_TO);
            cc = props.string("", PID_DISPLAY_CC);
            bcc = props.string("", PID_DISPLAY_BCC);
        }

        let mut extra = Metadata::new();
        if let Some(class) = props.string("", PID_MESSAGE_CLASS) {
            extra.insert("message_class".to_string(), MetadataValue::Text(class));
        }
        for (key, pid) in [
            ("created", PID_CREATION_TIME),
            ("modified", PID_LAST_MODIFICATION_TIME),
        ] {
            if let Some(ts) = timestamp(&fixed, pid) {
                extra.insert(key.to_string(), MetadataValue::DateTime(ts));
            }
        }

        Ok(Message {
            subject,
            from,
            to,
            cc,
            bcc,
            sent: timestamp(&fixed, PID_CLIENT_SUBMIT_TIME),
            received: timestamp(&fixed, PID_MESSAGE_DELIVERY_TIME),
            message_id: props.string("", PID_INTERNET_MESSAGE_ID),
            recipient_count: recipients.len(),
            body,
            body_format,
            attachments,
            extra,
        }
        .into_result(mime_type))
    }
}

struct Recipient {
    kind: u64,
    display: String,
}

struct Properties<'c, 'd> {
    cf: &'c mut Ole<'d>,
    code_page: u16,
}

impl Properties<'_, '_> {
    /// A string property of the storage at `dir` ("" for the message), as
    /// PT_UNICODE or, failing that, PT_STRING8. Empty values are `None`.
    fn string(&mut self, dir: &str, pid: u16) -> Option<String> {
        self.string_capped(dir, pid, MAX_STRING_PROPERTY_BYTES as usize)
    }

    fn string_capped(&mut self, dir: &str, pid: u16, cap: usize) -> Option<String> {
        let text = if let Some(bytes) = read_capped(self.cf, &substg(dir, pid, PT_UNICODE), cap) {
            ole::decode_utf16le(&bytes)
        } else {
            let bytes = read_capped(self.cf, &substg(dir, pid, PT_STRING8), cap)?;
            decode_string8(&bytes, self.code_page)
        };
        let text = text.trim_end_matches('\0').trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// The plain-text body, or the HTML body converted to text, and which
    /// one it was.
    fn body(&mut self, file_len: usize) -> Result<(String, &'static str)> {
        if let Some(body) = self.string_capped("", PID_BODY, file_len) {
            return Ok((body, "text"));
        }
        let html =
            read_capped(self.cf, &substg("", PID_BODY_HTML, PT_BINARY), file_len).or_else(|| {
                self.string_capped("", PID_BODY_HTML, file_len)
                    .map(String::into_bytes)
            });
        if let Some(html) = html {
            let parsed = HtmlParser.parse(&html, "text/html")?;
            if let Content::Text(text) = parsed.content {
                return Ok((text, "html"));
            }
        }
        if let Some(text) = self.rtf_body(file_len) {
            return Ok((text, "rtf"));
        }
        Ok((String::new(), "none"))
    }

    /// The text of the compressed RTF body, which some messages carry
    /// instead of a plain-text or HTML body. A body that will not
    /// decompress or parse counts as missing.
    fn rtf_body(&mut self, file_len: usize) -> Option<String> {
        let packed = read_capped(
            self.cf,
            &substg("", PID_RTF_COMPRESSED, PT_BINARY),
            file_len,
        )?;
        // No more than the RTF parser itself accepts.
        let rtf = compressed_rtf::decompress(&packed, FileSizeLimits::RTF).ok()?;
        match RtfParser.parse(&rtf, "application/rtf").ok()?.content {
            Content::Text(text) => Some(text),
            _ => None,
        }
    }

    fn sub_storages(&mut self, prefix: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .cf
            .read_root_storage()
            .filter(|e| e.is_storage() && e.name().starts_with(prefix))
            .map(|e| e.name().to_string())
            .collect();
        names.sort();
        names
    }

    fn recipients(&mut self) -> Vec<Recipient> {
        let mut out = Vec::new();
        for name in self
            .sub_storages(RECIPIENT_PREFIX)
            .into_iter()
            .take(MAX_MSG_LISTED_ITEMS)
        {
            let dir = format!("/{name}");
            let fixed = read_capped(
                self.cf,
                &format!("{dir}/{PROPERTIES_STREAM}"),
                MAX_STRING_PROPERTY_BYTES as usize,
            )
            .map(|p| fixed_properties(&p, SUB_OBJECT_PROPERTIES_HEADER))
            .unwrap_or_default();
            let kind = match fixed.get(&PID_RECIPIENT_TYPE) {
                Some(&(PT_LONG, value)) => value & 0x0F,
                _ => 1,
            };
            let display = address(
                self.string(&dir, PID_DISPLAY_NAME),
                self.string(&dir, PID_SMTP_ADDRESS)
                    .or_else(|| self.string(&dir, PID_EMAIL_ADDRESS)),
            );
            if let Some(display) = display {
                out.push(Recipient { kind, display });
            }
        }
        out
    }

    /// Each attachment as `name (N bytes)`, or `name (embedded message)`.
    fn attachments(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for (index, name) in self
            .sub_storages(ATTACHMENT_PREFIX)
            .into_iter()
            .take(MAX_MSG_LISTED_ITEMS)
            .enumerate()
        {
            let dir = format!("/{name}");
            let file_name = self
                .string(&dir, PID_ATTACH_LONG_FILENAME)
                .or_else(|| self.string(&dir, PID_ATTACH_FILENAME))
                .or_else(|| self.string(&dir, PID_DISPLAY_NAME))
                .unwrap_or_else(|| format!("attachment {}", index + 1));
            let data = self.cf.entry(substg(&dir, PID_ATTACH_DATA, PT_BINARY));
            let embedded = self.cf.entry(substg(&dir, PID_ATTACH_DATA, PT_OBJECT));
            out.push(match (data, embedded) {
                (Ok(entry), _) if entry.is_stream() => {
                    format!("{file_name} ({} bytes)", entry.len())
                }
                (_, Ok(entry)) if entry.is_storage() => format!("{file_name} (embedded message)"),
                _ => file_name,
            });
        }
        out
    }
}

/// `dir/__substg1.0_IIIITTTT`.
fn substg(dir: &str, pid: u16, ty: u16) -> String {
    format!("{dir}/__substg1.0_{pid:04X}{ty:04X}")
}

/// Read at most `cap` bytes of a stream, or `None` if it is missing.
fn read_capped(cf: &mut Ole<'_>, path: &str, cap: usize) -> Option<Vec<u8>> {
    let stream = cf.open_stream(path).ok()?;
    let mut out = Vec::new();
    stream.take(cap as u64).read_to_end(&mut out).ok()?;
    Some(out)
}

/// PT_STRING8 text in the message's Windows code page (950 Big5, 932
/// Shift_JIS, 65001 UTF-8, ...). An unknown code page decodes as
/// Windows-1252.
fn decode_string8(bytes: &[u8], code_page: u16) -> String {
    match codepage::to_encoding(code_page) {
        Some(encoding) => encoding.decode_without_bom_handling(bytes).0.into_owned(),
        None => ole::decode_cp1252(bytes),
    }
}

/// The fixed-length entries of a `__properties_version1.0` stream: property
/// id → (type, 8-byte value).
fn fixed_properties(stream: &[u8], header: usize) -> HashMap<u16, (u16, u64)> {
    let mut out = HashMap::new();
    let Some(entries) = stream.get(header..) else {
        return out;
    };
    let (entries, _rest) = entries.as_chunks::<16>();
    for entry in entries {
        let ty = u16::from_le_bytes([entry[0], entry[1]]);
        let pid = u16::from_le_bytes([entry[2], entry[3]]);
        let value = u64::from_le_bytes(entry[8..16].try_into().expect("8 bytes"));
        out.insert(pid, (ty, value));
    }
    out
}

fn timestamp(fixed: &HashMap<u16, (u16, u64)>, pid: u16) -> Option<jiff::Timestamp> {
    match fixed.get(&pid) {
        Some(&(PT_SYSTIME, ticks)) => ole::filetime_to_timestamp(ticks),
        _ => None,
    }
}

/// `Name <email>`, or whichever of the two is present. An Exchange address
/// (`/O=…`) is not an email address and is left out.
fn address(name: Option<String>, email: Option<String>) -> Option<String> {
    mail::address(name, email.filter(|e| !e.starts_with('/')))
}

fn recipients_of_type(recipients: &[Recipient], kind: u64) -> Option<String> {
    let list: Vec<&str> = recipients
        .iter()
        .filter(|r| r.kind == kind)
        .map(|r| r.display.as_str())
        .collect();
    (!list.is_empty()).then(|| list.join("; "))
}

#[cfg(test)]
pub(crate) mod test_support {
    //! Build `.msg` containers for tests.
    use std::io::{Cursor, Write};

    /// A property value to write.
    pub(crate) enum Value<'a> {
        Unicode(&'a str),
        String8(&'a [u8]),
        Binary(&'a [u8]),
        Long(u32),
        Time(u64),
    }

    /// A storage (the message, a recipient or an attachment) and its
    /// properties.
    pub(crate) struct Object<'a> {
        pub(crate) path: String,
        pub(crate) header: usize,
        pub(crate) properties: Vec<(u16, Value<'a>)>,
    }

    /// Write `objects` into an OLE2 container. Fixed-length values go into
    /// each storage's `__properties_version1.0`, the rest into
    /// `__substg1.0_` streams.
    pub(crate) fn build_msg(objects: &[Object<'_>]) -> Vec<u8> {
        let mut cf = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
        for object in objects {
            if !object.path.is_empty() {
                cf.create_storage(&object.path).unwrap();
            }
            let mut fixed = vec![0u8; object.header];
            for (pid, value) in &object.properties {
                let (ty, stream, fixed_value): (u16, Option<Vec<u8>>, u64) = match value {
                    Value::Unicode(s) => {
                        let bytes: Vec<u8> = s
                            .encode_utf16()
                            .chain([0])
                            .flat_map(u16::to_le_bytes)
                            .collect();
                        (0x001F, Some(bytes), 0)
                    }
                    Value::String8(b) => {
                        let mut bytes = b.to_vec();
                        bytes.push(0);
                        (0x001E, Some(bytes), 0)
                    }
                    Value::Binary(b) => (0x0102, Some(b.to_vec()), 0),
                    Value::Long(v) => (0x0003, None, u64::from(*v)),
                    Value::Time(t) => (0x0040, None, *t),
                };
                let fixed_value = match &stream {
                    Some(bytes) => bytes.len() as u64,
                    None => fixed_value,
                };
                fixed.extend(u32::from(ty).to_le_bytes()[..2].iter());
                fixed.extend(pid.to_le_bytes());
                fixed.extend(6u32.to_le_bytes());
                fixed.extend(fixed_value.to_le_bytes());
                if let Some(bytes) = stream {
                    let name = format!("{}/__substg1.0_{pid:04X}{ty:04X}", object.path);
                    cf.create_stream(&name).unwrap().write_all(&bytes).unwrap();
                }
            }
            let name = format!("{}/__properties_version1.0", object.path);
            cf.create_stream(&name).unwrap().write_all(&fixed).unwrap();
        }
        cf.flush().unwrap();
        cf.into_inner().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{Object, Value, build_msg};
    use super::*;

    fn message(properties: Vec<(u16, Value<'_>)>) -> Object<'_> {
        Object {
            path: String::new(),
            header: MESSAGE_PROPERTIES_HEADER,
            properties,
        }
    }

    fn parse(data: &[u8]) -> ExtractionResult {
        MsgParser.parse(data, "application/vnd.ms-outlook").unwrap()
    }

    fn text(result: &ExtractionResult) -> &str {
        match &result.content {
            Content::Text(t) => t,
            other => panic!("expected text, got {other:?}"),
        }
    }

    fn meta(result: &ExtractionResult, key: &str) -> Option<String> {
        match result.metadata.get(key) {
            Some(MetadataValue::Text(t)) => Some(t.clone()),
            None => None,
            other => panic!("{key}: {other:?}"),
        }
    }

    #[test]
    fn reads_headers_recipients_body_and_attachments() {
        let data = build_msg(&[
            message(vec![
                (PID_SUBJECT, Value::Unicode("Lunch – Friday?")),
                (PID_SENDER_NAME, Value::Unicode("Alice")),
                (PID_SENDER_SMTP_ADDRESS, Value::Unicode("alice@example.com")),
                (PID_BODY, Value::Unicode("See you at noon.\r\n")),
                // 2026-12-01T10:00:00Z
                (PID_CLIENT_SUBMIT_TIME, Value::Time(134_405_928_000_000_000)),
            ]),
            Object {
                path: "/__recip_version1.0_#00000000".into(),
                header: SUB_OBJECT_PROPERTIES_HEADER,
                properties: vec![
                    (PID_RECIPIENT_TYPE, Value::Long(1)),
                    (PID_DISPLAY_NAME, Value::Unicode("Bob")),
                    (PID_SMTP_ADDRESS, Value::Unicode("bob@example.com")),
                ],
            },
            Object {
                path: "/__recip_version1.0_#00000001".into(),
                header: SUB_OBJECT_PROPERTIES_HEADER,
                properties: vec![
                    (PID_RECIPIENT_TYPE, Value::Long(2)),
                    (PID_DISPLAY_NAME, Value::Unicode("Carol")),
                    // An Exchange address is not shown.
                    (PID_EMAIL_ADDRESS, Value::Unicode("/O=EXAMPLE/CN=CAROL")),
                ],
            },
            Object {
                path: "/__attach_version1.0_#00000000".into(),
                header: SUB_OBJECT_PROPERTIES_HEADER,
                properties: vec![
                    (PID_ATTACH_LONG_FILENAME, Value::Unicode("menu.pdf")),
                    (PID_ATTACH_DATA, Value::Binary(&[7; 1234])),
                ],
            },
        ]);
        let r = parse(&data);
        assert_eq!(meta(&r, "subject").as_deref(), Some("Lunch – Friday?"));
        assert_eq!(
            meta(&r, "from").as_deref(),
            Some("Alice <alice@example.com>")
        );
        assert_eq!(meta(&r, "to").as_deref(), Some("Bob <bob@example.com>"));
        assert_eq!(meta(&r, "cc").as_deref(), Some("Carol"));
        assert_eq!(meta(&r, "body_format").as_deref(), Some("text"));
        assert_eq!(
            r.metadata.get("sent"),
            Some(&MetadataValue::DateTime(
                "2026-12-01T10:00:00Z".parse().unwrap()
            ))
        );
        assert_eq!(
            r.metadata.get("attachments"),
            Some(&MetadataValue::List(vec![MetadataValue::Text(
                "menu.pdf (1234 bytes)".into()
            )]))
        );
        assert_eq!(
            text(&r),
            "From: Alice <alice@example.com>\n\
             To: Bob <bob@example.com>\n\
             Cc: Carol\n\
             Date: 2026-12-01T10:00:00Z\n\
             Subject: Lunch – Friday?\n\
             \n\
             See you at noon.\n\
             \n\
             Attachments:\n\
             - menu.pdf (1234 bytes)\n"
        );
    }

    #[test]
    fn falls_back_to_the_html_body_and_string8_properties() {
        let data = build_msg(&[message(vec![
            (PID_MESSAGE_CODEPAGE, Value::Long(1252)),
            (PID_SUBJECT, Value::String8(b"Caf\xe9 menu")),
            (PID_DISPLAY_TO, Value::String8(b"Bob; Carol")),
            (
                PID_BODY_HTML,
                Value::Binary(b"<html><body><p>Soup of the day</p></body></html>"),
            ),
        ])]);
        let r = parse(&data);
        assert_eq!(meta(&r, "subject").as_deref(), Some("Café menu"));
        assert_eq!(meta(&r, "to").as_deref(), Some("Bob; Carol"));
        assert_eq!(meta(&r, "body_format").as_deref(), Some("html"));
        assert!(text(&r).contains("Soup of the day"), "{}", text(&r));
    }

    #[test]
    fn falls_back_to_the_compressed_rtf_body() {
        // Big5 text in the RTF ("中文" is A4 A4 A4 E5), as Outlook writes it.
        let rtf = b"{\\rtf1\\ansi\\ansicpg950\\deff0{\\fonttbl{\\f0 PMingLiU;}}\\pard\\f0 Hello \\'a4\\'a4\\'a4\\'e5 world\\rquote s\\par Second line}";
        let packed = compressed_rtf::test_support::compress(rtf);
        let data = build_msg(&[message(vec![
            (PID_SUBJECT, Value::Unicode("RTF only")),
            (PID_RTF_COMPRESSED, Value::Binary(&packed)),
        ])]);
        let r = parse(&data);
        assert_eq!(meta(&r, "body_format").as_deref(), Some("rtf"));
        assert!(
            text(&r).contains("Hello \u{4e2d}\u{6587} world\u{2019}s\nSecond line"),
            "{}",
            text(&r)
        );
    }

    #[test]
    fn the_plain_and_html_bodies_win_over_rtf() {
        let packed = compressed_rtf::test_support::compress(b"{\\rtf1 from RTF}");
        let data = build_msg(&[message(vec![
            (PID_BODY, Value::Unicode("from plain")),
            (PID_RTF_COMPRESSED, Value::Binary(&packed)),
        ])]);
        let r = parse(&data);
        assert_eq!(meta(&r, "body_format").as_deref(), Some("text"));
        assert!(text(&r).contains("from plain"));
        assert!(!text(&r).contains("from RTF"));
    }

    #[test]
    fn a_damaged_rtf_body_counts_as_no_body() {
        let mut packed = compressed_rtf::test_support::compress(b"{\\rtf1 lost}");
        packed[8..12].copy_from_slice(b"????");
        let data = build_msg(&[message(vec![
            (PID_SUBJECT, Value::Unicode("Damaged")),
            (PID_RTF_COMPRESSED, Value::Binary(&packed)),
        ])]);
        let r = parse(&data);
        assert_eq!(meta(&r, "body_format").as_deref(), Some("none"));
        assert_eq!(meta(&r, "subject").as_deref(), Some("Damaged"));
    }

    #[test]
    fn string8_values_use_the_declared_code_page() {
        let data = build_msg(&[message(vec![
            (PID_INTERNET_CPID, Value::Long(950)),
            // "測試" in Big5.
            (PID_SUBJECT, Value::String8(b"\xb4\xfa\xb8\xd5")),
        ])]);
        assert_eq!(meta(&parse(&data), "subject").as_deref(), Some("測試"));
        assert_eq!(decode_string8(b"Caf\xe9", 12345), "Café");
    }

    #[test]
    fn a_message_with_no_body_still_parses() {
        let r = parse(&build_msg(&[message(vec![(
            PID_SUBJECT,
            Value::Unicode("Empty"),
        )])]));
        assert_eq!(meta(&r, "body_format").as_deref(), Some("none"));
        assert_eq!(text(&r), "Subject: Empty\n");
    }

    #[test]
    fn other_ole2_files_are_refused() {
        let doc = super::super::ole::test_support::build_container(&[("WordDocument", b"x")]);
        let err = MsgParser
            .parse(&doc, "application/vnd.ms-outlook")
            .unwrap_err();
        assert!(err.to_string().contains("not an Outlook message"), "{err}");
        assert!(
            MsgParser
                .parse(b"not ole", "application/vnd.ms-outlook")
                .is_err()
        );
    }

    #[test]
    fn fixed_properties_ignore_a_short_or_truncated_stream() {
        assert!(fixed_properties(&[0; 10], MESSAGE_PROPERTIES_HEADER).is_empty());
        let mut stream = vec![0; MESSAGE_PROPERTIES_HEADER];
        stream.extend([0x03, 0, 0x15, 0x0C, 6, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
        stream.extend([1, 2, 3]);
        let fixed = fixed_properties(&stream, MESSAGE_PROPERTIES_HEADER);
        assert_eq!(fixed.get(&PID_RECIPIENT_TYPE), Some(&(PT_LONG, 2)));
        assert_eq!(fixed.len(), 1);
    }
}
