//! Email messages (`.eml`, `message/rfc822`): an RFC 5322 message with MIME
//! parts, read with the `mailparse` crate.

use mailparse::{
    DispositionType, MailAddr, MailHeaderMap, ParsedMail, addrparse_header, dateparse,
};

use crate::core::{Content, Error, ExtractionResult, Result};
use crate::detection::detector::skip_mbox_envelope;
use crate::parsers::Parser;
use crate::parsers::text::HtmlParser;
use crate::utils::security::{FileSizeLimits, validate_file_size};

use super::mail::{MAX_MSG_LISTED_ITEMS, Message, address};

/// Parser for email messages (`.eml`)
pub struct EmlParser;

impl Parser for EmlParser {
    fn name(&self) -> &str {
        "EmlParser"
    }

    fn supported_types(&self) -> &[&str] {
        &["message/rfc822"]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        validate_file_size(data, FileSizeLimits::EML, "EML")?;
        let mail = mailparse::parse_mail(skip_mbox_envelope(data))
            .map_err(|e| Error::CorruptedFile(format!("invalid email message: {e}")))?;
        if mail.headers.is_empty() {
            return Err(Error::CorruptedFile(
                "invalid email message: no header fields".to_string(),
            ));
        }

        let mut recipient_count = 0;
        let mut addresses = |name: &str| {
            let (list, count) = address_list(&mail, name);
            recipient_count += count;
            list
        };
        let to = addresses("To");
        let cc = addresses("Cc");
        let bcc = addresses("Bcc");
        let from = address_list(&mail, "From").0;

        let mut parts = Parts::default();
        parts.walk(&mail);
        let (body, body_format) = match (parts.plain, parts.html) {
            (Some(plain), _) => (plain, "text"),
            (None, Some(html)) => match HtmlParser.parse(html.as_bytes(), "text/html")?.content {
                Content::Text(text) => (text, "html"),
                _ => (String::new(), "none"),
            },
            (None, None) => (String::new(), "none"),
        };

        Ok(Message {
            subject: header(&mail, "Subject"),
            from,
            to,
            cc,
            bcc,
            sent: header(&mail, "Date")
                .and_then(|date| dateparse(&date).ok())
                .and_then(|secs| jiff::Timestamp::from_second(secs).ok()),
            received: None,
            message_id: header(&mail, "Message-ID"),
            recipient_count,
            body,
            body_format,
            attachments: parts.attachments,
            extra: Default::default(),
        }
        .into_result(mime_type))
    }
}

/// The first `name` header, decoded (RFC 2047 encoded words), trimmed;
/// `None` when missing or empty.
fn header(mail: &ParsedMail<'_>, name: &str) -> Option<String> {
    let value = mail.headers.get_first_value(name)?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// The addresses in the first `name` header as `Name <address>` joined with
/// `; `, and how many there are. A header that does not parse as addresses
/// is kept as written and counts as one.
fn address_list(mail: &ParsedMail<'_>, name: &str) -> (Option<String>, usize) {
    let Some(raw) = mail.headers.get_first_header(name) else {
        return (None, 0);
    };
    let Ok(list) = addrparse_header(raw) else {
        let value = header(mail, name);
        let count = usize::from(value.is_some());
        return (value, count);
    };
    let mut shown = Vec::new();
    for addr in list.iter() {
        match addr {
            MailAddr::Single(info) => {
                shown.extend(address(info.display_name.clone(), Some(info.addr.clone())))
            }
            MailAddr::Group(group) => {
                let members: Vec<String> = group
                    .addrs
                    .iter()
                    .filter_map(|info| address(info.display_name.clone(), Some(info.addr.clone())))
                    .collect();
                shown.push(format!("{}: {}", group.group_name, members.join(", ")));
            }
        }
    }
    let count = list.count_addrs();
    ((!shown.is_empty()).then(|| shown.join("; ")), count)
}

/// The first plain-text and HTML body parts, and the attachments, in
/// document order.
#[derive(Default)]
struct Parts {
    plain: Option<String>,
    html: Option<String>,
    attachments: Vec<String>,
}

impl Parts {
    fn walk(&mut self, part: &ParsedMail<'_>) {
        let mimetype = part.ctype.mimetype.to_ascii_lowercase();
        if mimetype.starts_with("multipart/") {
            for sub in &part.subparts {
                self.walk(sub);
            }
            return;
        }
        let disposition = part.get_content_disposition();
        let file_name = disposition
            .params
            .get("filename")
            .or_else(|| part.ctype.params.get("name"))
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty());
        let is_attachment = disposition.disposition == DispositionType::Attachment
            || file_name.is_some()
            || mimetype == "message/rfc822";

        if !is_attachment {
            let slot = match mimetype.as_str() {
                "text/plain" => &mut self.plain,
                "text/html" => &mut self.html,
                _ => return,
            };
            if slot.is_none()
                && let Ok(text) = part.get_body()
            {
                *slot = Some(text);
            }
            return;
        }

        if self.attachments.len() >= MAX_MSG_LISTED_ITEMS {
            return;
        }
        let index = self.attachments.len() + 1;
        let name = file_name.unwrap_or_else(|| format!("attachment {index}"));
        self.attachments.push(if mimetype == "message/rfc822" {
            format!("{name} (embedded message)")
        } else {
            match part.get_body_raw() {
                Ok(bytes) => format!("{name} ({} bytes)", bytes.len()),
                Err(_) => name,
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::MetadataValue;

    fn parse(data: &str) -> ExtractionResult {
        EmlParser.parse(data.as_bytes(), "message/rfc822").unwrap()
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
    fn reads_a_multipart_message() {
        let r = parse(
            "From: Alice <alice@example.com>\r\n\
             To: Bob <bob@example.com>, carol@example.com\r\n\
             Subject: =?UTF-8?Q?Caf=C3=A9_plans?=\r\n\
             Date: Tue, 01 Dec 2026 11:00:00 +0100\r\n\
             Message-ID: <abc@example.com>\r\n\
             MIME-Version: 1.0\r\n\
             Content-Type: multipart/mixed; boundary=\"outer\"\r\n\
             \r\n\
             --outer\r\n\
             Content-Type: multipart/alternative; boundary=\"inner\"\r\n\
             \r\n\
             --inner\r\n\
             Content-Type: text/plain; charset=utf-8\r\n\
             Content-Transfer-Encoding: quoted-printable\r\n\
             \r\n\
             Meet at the caf=C3=A9.\r\n\
             --inner\r\n\
             Content-Type: text/html; charset=utf-8\r\n\
             \r\n\
             <p>Meet at the <b>caf\u{e9}</b>.</p>\r\n\
             --inner--\r\n\
             --outer\r\n\
             Content-Type: text/csv; name=\"menu.csv\"\r\n\
             Content-Disposition: attachment; filename=\"menu.csv\"\r\n\
             Content-Transfer-Encoding: base64\r\n\
             \r\n\
             aXRlbSxwcmljZQpzb3VwLDQK\r\n\
             --outer--\r\n",
        );
        assert_eq!(meta(&r, "subject").as_deref(), Some("Café plans"));
        assert_eq!(
            meta(&r, "from").as_deref(),
            Some("Alice <alice@example.com>")
        );
        assert_eq!(
            meta(&r, "to").as_deref(),
            Some("Bob <bob@example.com>; carol@example.com")
        );
        assert_eq!(meta(&r, "message_id").as_deref(), Some("<abc@example.com>"));
        assert_eq!(meta(&r, "body_format").as_deref(), Some("text"));
        assert_eq!(
            r.metadata.get("recipient_count"),
            Some(&MetadataValue::Number(2))
        );
        assert_eq!(
            r.metadata.get("sent"),
            Some(&MetadataValue::DateTime(
                "2026-12-01T10:00:00Z".parse().unwrap()
            ))
        );
        assert_eq!(
            text(&r),
            "From: Alice <alice@example.com>\n\
             To: Bob <bob@example.com>; carol@example.com\n\
             Date: 2026-12-01T10:00:00Z\n\
             Subject: Café plans\n\
             \n\
             Meet at the café.\n\
             \n\
             Attachments:\n\
             - menu.csv (18 bytes)\n"
        );
    }

    #[test]
    fn decodes_a_latin1_body_and_falls_back_to_html() {
        let latin1 = b"From: a@example.com\r\nSubject: Hi\r\n\
            Content-Type: text/plain; charset=iso-8859-1\r\n\r\nCaf\xe9\r\n";
        let r = EmlParser.parse(latin1, "message/rfc822").unwrap();
        assert!(text(&r).ends_with("\nCafé\n"), "{}", text(&r));

        let r = parse(
            "From: a@example.com\r\nContent-Type: text/html\r\n\r\n\
             <html><body><h1>Soup</h1><p>of the day</p></body></html>\r\n",
        );
        assert_eq!(meta(&r, "body_format").as_deref(), Some("html"));
        assert!(text(&r).contains("Soup") && text(&r).contains("of the day"));
    }

    #[test]
    fn lists_attached_messages_and_inline_files() {
        let r = parse(
            "From: a@example.com\r\n\
             Content-Type: multipart/mixed; boundary=b\r\n\r\n\
             --b\r\nContent-Type: text/plain\r\n\r\nSee attached.\r\n\
             --b\r\nContent-Type: message/rfc822\r\n\r\n\
             From: c@example.com\r\nSubject: Original\r\n\r\nOld text\r\n\
             --b\r\nContent-Type: image/png; name=logo.png\r\n\
             Content-Disposition: inline\r\nContent-Transfer-Encoding: base64\r\n\r\n\
             iVBORw0KGgo=\r\n\
             --b--\r\n",
        );
        assert_eq!(
            r.metadata.get("attachments"),
            Some(&MetadataValue::List(vec![
                MetadataValue::Text("attachment 1 (embedded message)".into()),
                MetadataValue::Text("logo.png (8 bytes)".into()),
            ]))
        );
        assert!(!text(&r).contains("Old text"));
    }

    #[test]
    fn skips_an_mbox_envelope_line() {
        let r = parse(
            "From alice@example.com Tue Dec  1 10:00:00 2026\n\
             From: alice@example.com\nSubject: Saved by mutt\n\nHello\n",
        );
        assert_eq!(meta(&r, "subject").as_deref(), Some("Saved by mutt"));
        assert_eq!(meta(&r, "from").as_deref(), Some("alice@example.com"));
    }

    #[test]
    fn rejects_input_without_headers() {
        assert!(EmlParser.parse(b"", "message/rfc822").is_err());
        assert!(
            EmlParser
                .parse(b"\r\njust a body\r\n", "message/rfc822")
                .is_err()
        );
    }
}
