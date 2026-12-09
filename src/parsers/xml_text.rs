//! Text events for quick-xml readers, with entity references resolved.
//!
//! quick-xml reports an entity or character reference (`&amp;`, `&#38;`) as
//! its own `Event::GeneralRef`, between `Event::Text` events. A parser that
//! reads only `Event::Text` drops those characters, and trimming each piece on
//! its own drops the spaces around them (`A &amp; B` would become `A&B`).
//! [`TextEvents`] joins each run of text and references into one string
//! before trimming, so parsers see the text as written.

use quick_xml::Reader;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesRef, Event};

/// One event from [`TextEvents::next`].
pub(crate) enum XmlEvent<'a> {
    /// A run of text and references, joined and resolved; trimmed, and never
    /// empty, when the reader trims.
    Text(String),
    /// Any other event: never `Event::Text` or `Event::GeneralRef`.
    Other(Event<'a>),
}

/// A quick-xml reader over a string that yields [`XmlEvent`]s.
pub(crate) struct TextEvents<'a> {
    reader: Reader<&'a [u8]>,
    trim: bool,
    pending: Option<Event<'a>>,
}

impl<'a> TextEvents<'a> {
    /// Read `xml`. With `trim`, whitespace around each text run is removed
    /// and whitespace-only runs are skipped.
    pub(crate) fn new(xml: &'a str, trim: bool) -> Self {
        Self {
            reader: Reader::from_str(xml),
            trim,
            pending: None,
        }
    }

    /// The reader's position in the input, in bytes; after an error, where
    /// the error was found.
    pub(crate) fn buffer_position(&self) -> u64 {
        self.reader.buffer_position()
    }

    /// The next event. After `Event::Eof` it keeps returning `Event::Eof`.
    pub(crate) fn next(&mut self) -> quick_xml::Result<XmlEvent<'a>> {
        let mut text: Option<String> = None;
        loop {
            let event = match self.pending.take() {
                Some(event) => event,
                None => self.reader.read_event()?,
            };
            match event {
                Event::Text(t) => text
                    .get_or_insert_with(String::new)
                    .push_str(&t.xml10_content()),
                Event::GeneralRef(r) => push_ref(text.get_or_insert_with(String::new), &r),
                other => {
                    if let Some(run) = text.take() {
                        let run = if self.trim {
                            run.trim().to_string()
                        } else {
                            run
                        };
                        if !run.is_empty() {
                            self.pending = Some(other);
                            return Ok(XmlEvent::Text(run));
                        }
                    }
                    return Ok(XmlEvent::Other(other));
                }
            }
        }
    }
}

/// Append the text a reference stands for. A reference that can't be
/// resolved (an undeclared entity, a bad character number) is kept as
/// written rather than failing the whole document.
fn push_ref(out: &mut String, r: &BytesRef<'_>) {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        out.push(c);
    } else if let Some(s) = resolve_xml_entity(r) {
        out.push_str(s);
    } else {
        out.push('&');
        out.push_str(r);
        out.push(';');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every text run, in order, until end of file.
    fn texts(xml: &str, trim: bool) -> Vec<String> {
        let mut events = TextEvents::new(xml, trim);
        let mut out = Vec::new();
        loop {
            match events.next().unwrap() {
                XmlEvent::Text(t) => out.push(t),
                XmlEvent::Other(Event::Eof) => return out,
                XmlEvent::Other(_) => {}
            }
        }
    }

    #[test]
    fn joins_text_and_entity_references_before_trimming() {
        assert_eq!(texts("<a> A &amp; B </a>", true), ["A & B"]);
    }

    #[test]
    fn resolves_character_references() {
        assert_eq!(texts("<a>x&#38;y&#x41;</a>", true), ["x&yA"]);
    }

    #[test]
    fn keeps_unknown_entities_as_written() {
        assert_eq!(texts("<a>a&nbsp;b</a>", true), ["a&nbsp;b"]);
    }

    #[test]
    fn trim_skips_whitespace_only_runs() {
        assert_eq!(texts("<a>\n  <b>x</b>\n</a>", true), ["x"]);
        assert_eq!(texts("<a> <b>x</b></a>", false), [" ", "x"]);
    }

    #[test]
    fn returns_the_event_that_ended_a_text_run() {
        let mut events = TextEvents::new("<a>t</a>", true);
        assert!(matches!(
            events.next().unwrap(),
            XmlEvent::Other(Event::Start(_))
        ));
        assert!(matches!(events.next().unwrap(), XmlEvent::Text(t) if t == "t"));
        assert!(matches!(
            events.next().unwrap(),
            XmlEvent::Other(Event::End(_))
        ));
        assert!(matches!(
            events.next().unwrap(),
            XmlEvent::Other(Event::Eof)
        ));
        assert!(matches!(
            events.next().unwrap(),
            XmlEvent::Other(Event::Eof)
        ));
    }
}
