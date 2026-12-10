//! The extraction result shared by the email parsers (Outlook `.msg`,
//! `.eml`): a header block, the body and the attachment list as text, and
//! the same metadata keys for both formats.

use crate::core::{Content, ExtractionResult, Metadata, MetadataValue};

/// Recipients or attachments listed beyond this many are counted but not read.
pub const MAX_MSG_LISTED_ITEMS: usize = 1000;

/// What an email parser read from a message.
#[derive(Default)]
pub(crate) struct Message {
    pub(crate) subject: Option<String>,
    /// `Name <address>`, or whichever of the two is known.
    pub(crate) from: Option<String>,
    pub(crate) to: Option<String>,
    pub(crate) cc: Option<String>,
    pub(crate) bcc: Option<String>,
    pub(crate) sent: Option<jiff::Timestamp>,
    /// Shown as the `Date:` line when there is no `sent`.
    pub(crate) received: Option<jiff::Timestamp>,
    pub(crate) message_id: Option<String>,
    pub(crate) recipient_count: usize,
    pub(crate) body: String,
    /// `text`, `html` or `none`.
    pub(crate) body_format: &'static str,
    /// Each attachment as `name (N bytes)` or `name (embedded message)`.
    pub(crate) attachments: Vec<String>,
    /// Format-specific metadata, added as is.
    pub(crate) extra: Metadata,
}

impl Message {
    /// The content is a `From:`/`To:`/`Cc:`/`Bcc:`/`Date:`/`Subject:` header
    /// block, the body, then an `Attachments:` list.
    pub(crate) fn into_result(self, mime_type: &str) -> ExtractionResult {
        let mut metadata = self.extra;
        for (key, value) in [
            ("subject", &self.subject),
            ("title", &self.subject),
            ("from", &self.from),
            ("author", &self.from),
            ("to", &self.to),
            ("cc", &self.cc),
            ("bcc", &self.bcc),
            ("message_id", &self.message_id),
        ] {
            if let Some(value) = value {
                metadata.insert(key.to_string(), MetadataValue::Text(value.clone()));
            }
        }
        for (key, value) in [("sent", self.sent), ("received", self.received)] {
            if let Some(ts) = value {
                metadata.insert(key.to_string(), MetadataValue::DateTime(ts));
            }
        }
        metadata.insert(
            "recipient_count".to_string(),
            MetadataValue::Number(self.recipient_count as i64),
        );
        metadata.insert(
            "attachment_count".to_string(),
            MetadataValue::Number(self.attachments.len() as i64),
        );
        if !self.attachments.is_empty() {
            metadata.insert(
                "attachments".to_string(),
                MetadataValue::List(
                    self.attachments
                        .iter()
                        .map(|a| MetadataValue::Text(a.clone()))
                        .collect(),
                ),
            );
        }
        metadata.insert(
            "body_format".to_string(),
            MetadataValue::Text(self.body_format.to_string()),
        );

        let mut text = String::new();
        let date = self.sent.or(self.received).map(|ts| ts.to_string());
        for (label, value) in [
            ("From", &self.from),
            ("To", &self.to),
            ("Cc", &self.cc),
            ("Bcc", &self.bcc),
            ("Date", &date),
            ("Subject", &self.subject),
        ] {
            if let Some(value) = value {
                text.push_str(&format!("{label}: {value}\n"));
            }
        }
        let body = self.body.trim_end();
        if !body.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(body);
            text.push('\n');
        }
        if !self.attachments.is_empty() {
            text.push_str("\nAttachments:\n");
            for attachment in &self.attachments {
                text.push_str(&format!("- {attachment}\n"));
            }
        }

        ExtractionResult {
            mime_type: mime_type.to_string(),
            content: Content::Text(text),
            metadata,
            detection_confidence: 0.0,
        }
    }
}

/// `Name <email>`, or whichever of the two is present.
pub(crate) fn address(name: Option<String>, email: Option<String>) -> Option<String> {
    match (name, email) {
        (Some(name), Some(email)) if name != email => Some(format!("{name} <{email}>")),
        (Some(name), _) => Some(name),
        (None, email) => email,
    }
}
