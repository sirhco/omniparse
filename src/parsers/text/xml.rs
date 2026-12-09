//! XML parser

use crate::core::{Content, Error, ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::parsers::xml_text::{TextEvents, XmlEvent};
use quick_xml::events::Event;
use std::collections::HashSet;

/// Parser for XML files
pub struct XmlParser;

impl XmlParser {
    /// Extract text content and metadata from XML
    fn parse_xml(data: &[u8]) -> Result<(String, Option<String>, Vec<String>)> {
        let xml = String::from_utf8_lossy(data);
        let mut events = TextEvents::new(&xml, true);

        let mut text_content = Vec::new();
        let mut root_element: Option<String> = None;
        let mut namespaces = HashSet::new();

        loop {
            match events.next() {
                Ok(XmlEvent::Other(Event::Start(e))) | Ok(XmlEvent::Other(Event::Empty(e))) => {
                    // Capture root element
                    if root_element.is_none() {
                        let name = e.name().as_ref().to_string();
                        root_element = Some(name);
                    }

                    // Extract namespaces from attributes
                    for attr in e.attributes().flatten() {
                        let key = attr.key.as_ref();
                        if key.starts_with("xmlns") {
                            let value = attr.value.to_string();
                            namespaces.insert(value);
                        }
                    }
                }
                Ok(XmlEvent::Text(text)) => {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        text_content.push(trimmed.to_string());
                    }
                }
                Ok(XmlEvent::Other(Event::Eof)) => break,
                Err(e) => {
                    return Err(Error::ParseError(format!(
                        "XML parsing error at position {}: {}",
                        events.buffer_position(),
                        e
                    )));
                }
                _ => {}
            }
        }

        let text = text_content.join(" ");
        let namespaces_vec: Vec<String> = namespaces.into_iter().collect();

        Ok((text, root_element, namespaces_vec))
    }
}

impl Parser for XmlParser {
    fn supported_types(&self) -> &[&str] {
        &["application/xml", "text/xml"]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        // Parse XML and extract content
        let (text, root_element, namespaces) = Self::parse_xml(data)?;

        // Build metadata
        let mut metadata = Metadata::new();

        if let Some(root) = root_element {
            metadata.insert("root_element".to_string(), MetadataValue::Text(root));
        }

        if !namespaces.is_empty() {
            metadata.insert(
                "namespaces".to_string(),
                MetadataValue::List(namespaces.into_iter().map(MetadataValue::Text).collect()),
            );
        }

        Ok(ExtractionResult {
            mime_type: mime_type.to_string(),
            content: Content::Text(text),
            metadata,
            detection_confidence: 0.0, // Will be set by the extractor
        })
    }

    fn name(&self) -> &str {
        "XmlParser"
    }
}
