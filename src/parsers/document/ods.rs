//! ODS (OpenDocument Spreadsheet) parser implementation

use crate::core::{Content, Error, ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::parsers::xml_text::{TextEvents, XmlEvent};
use crate::utils::security::{
    FileSizeLimits, check_xml_bomb, validate_file_size, validate_zip_structure,
};
use quick_xml::events::Event;
use std::io::{Cursor, Read};
use zip::ZipArchive;

/// Parser for OpenDocument Spreadsheet (ODS) files
pub struct OdsParser;

impl Parser for OdsParser {
    fn name(&self) -> &str {
        "OdsParser"
    }

    fn supported_types(&self) -> &[&str] {
        &[
            "application/vnd.oasis.opendocument.spreadsheet",
            "application/ods",
        ]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        // Validate file size
        validate_file_size(data, FileSizeLimits::ODS, "ODS")?;

        // Validate ZIP structure and check for ZIP bombs
        validate_zip_structure(data, Some(&["content.xml", "meta.xml"]))?;

        let cursor = Cursor::new(data);
        let mut archive = ZipArchive::new(cursor)
            .map_err(|e| Error::ParseError(format!("Failed to open ODS archive: {}", e)))?;

        // Extract text content from content.xml
        let (text, table_info) = extract_tables(&mut archive)?;

        // Extract metadata from meta.xml
        let mut metadata = extract_metadata(&mut archive)?;

        // Add table information to metadata
        metadata.insert(
            "table_count".to_string(),
            MetadataValue::Number(table_info.len() as i64),
        );

        let table_names: Vec<String> = table_info.iter().map(|t| t.name.clone()).collect();
        metadata.insert(
            "table_names".to_string(),
            MetadataValue::Text(table_names.join(", ")),
        );

        Ok(ExtractionResult {
            mime_type: mime_type.to_string(),
            content: Content::Text(text),
            metadata,
            detection_confidence: 0.95,
        })
    }
}

/// Columns in an ODS row (the ODF and Excel limit); repeats never go past it.
const MAX_COLUMNS: usize = 16_384;

/// Most memory, in bytes, that `number-columns-repeated` may add to one
/// document: a tiny cell can claim billions of repeats.
const MAX_REPEAT_OUTPUT: usize = 64 * 1024 * 1024;

/// One row's cells, with `number-columns-repeated` expanded within limits.
#[derive(Default)]
struct RowBuilder {
    cells: Vec<String>,
    /// Empty cells since the last cell with text. They are written only when
    /// a later cell in the row has text, so the empty cells LibreOffice pads
    /// every row with add no columns.
    pending_empty: usize,
}

impl RowBuilder {
    /// Add a cell repeated `repeat` times, charging what repetition adds
    /// against `budget` (bytes, shared by the whole document).
    fn push(&mut self, text: String, repeat: usize, budget: &mut usize) {
        if text.is_empty() {
            self.pending_empty = self.pending_empty.saturating_add(repeat);
            return;
        }
        let room = MAX_COLUMNS.saturating_sub(self.cells.len());
        if room == 0 {
            return;
        }
        let slot = std::mem::size_of::<String>();
        let empties = self.pending_empty.min(room - 1).min(*budget / slot);
        *budget -= empties * slot;
        self.cells
            .extend(std::iter::repeat_n(String::new(), empties));
        self.pending_empty = 0;

        let cost = text.len() + slot;
        let room = MAX_COLUMNS - self.cells.len();
        let extra = (repeat.min(room) - 1).min(*budget / cost);
        *budget -= extra * cost;
        self.cells.extend(std::iter::repeat_n(text, extra + 1));
    }

    /// The finished row's cells, without trailing empty cells.
    fn finish(&mut self) -> Vec<String> {
        self.pending_empty = 0;
        std::mem::take(&mut self.cells)
    }
}

/// Information about a table in the spreadsheet
struct TableInfo {
    name: String,
}

/// Extract tables from content.xml
fn extract_tables(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<(String, Vec<TableInfo>)> {
    let mut content_file = archive
        .by_name("content.xml")
        .map_err(|e| Error::ParseError(format!("Failed to find content.xml: {}", e)))?;

    let mut xml_content = String::new();
    content_file
        .read_to_string(&mut xml_content)
        .map_err(|e| Error::ParseError(format!("Failed to read content.xml: {}", e)))?;

    // Check for XML bombs
    check_xml_bomb(&xml_content)?;

    parse_tables(&xml_content)
}

/// Parse tables from content.xml
fn parse_tables(xml_content: &str) -> Result<(String, Vec<TableInfo>)> {
    let mut events = TextEvents::new(xml_content, true);

    let mut all_text = String::new();
    let mut table_info = Vec::new();

    let mut in_table = false;
    let mut in_row = false;
    let mut in_cell = false;
    let mut current_table_name = String::new();
    let mut row = RowBuilder::default();
    let mut cell_text = String::new();
    let mut cell_repeat = 1;
    let mut repeat_budget = MAX_REPEAT_OUTPUT;
    let mut all_rows = Vec::new();

    loop {
        match events.next() {
            Ok(XmlEvent::Other(event @ (Event::Start(_) | Event::Empty(_)))) => {
                let self_closing = matches!(event, Event::Empty(_));
                let (Event::Start(e) | Event::Empty(e)) = &event else {
                    unreachable!("matched Start or Empty above")
                };
                let name = e.name();
                let local_name_bytes = name.local_name();
                let local_name = local_name_bytes.as_ref();

                match local_name {
                    "table" => {
                        in_table = true;
                        // Extract table name from table:name attribute
                        for attr in e.attributes() {
                            if let Ok(attr) = attr
                                && attr.key.local_name().as_ref() == "name"
                            {
                                current_table_name = attr.value.to_string();
                                break;
                            }
                        }
                    }
                    "table-row" if in_table => {
                        in_row = true;
                        row.finish();
                    }
                    "table-cell" if in_row => {
                        cell_repeat = 1;
                        for attr in e.attributes() {
                            if let Ok(attr) = attr
                                && attr.key.local_name().as_ref() == "number-columns-repeated"
                            {
                                cell_repeat = attr.value.parse::<usize>().unwrap_or(1).max(1);
                            }
                        }
                        cell_text.clear();
                        if self_closing {
                            // `<table:table-cell/>` has no end tag: it is
                            // complete (and empty) now.
                            row.push(String::new(), cell_repeat, &mut repeat_budget);
                        } else {
                            in_cell = true;
                        }
                    }
                    "p" if in_cell => {
                        // Paragraph inside cell - we'll collect text
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Text(content)) if in_cell => {
                let text = content.trim();
                if !text.is_empty() {
                    if !cell_text.is_empty() {
                        cell_text.push(' ');
                    }
                    cell_text.push_str(text);
                }
            }
            Ok(XmlEvent::Other(Event::End(ref e))) => {
                let name = e.name();
                let local_name_bytes = name.local_name();
                let local_name = local_name_bytes.as_ref();

                match local_name {
                    "table-cell" if in_cell => {
                        in_cell = false;
                        row.push(
                            std::mem::take(&mut cell_text),
                            cell_repeat,
                            &mut repeat_budget,
                        );
                    }
                    "table-row" => {
                        in_row = false;
                        // A blank row keeps its place as an empty line;
                        // blank rows at the end of the table are dropped.
                        all_rows.push(row.finish());
                    }
                    "table" => {
                        in_table = false;
                        while all_rows.last().is_some_and(Vec::is_empty) {
                            all_rows.pop();
                        }

                        // Format table content
                        if !all_text.is_empty() {
                            all_text.push_str("\n\n");
                        }
                        all_text.push_str(&format!("=== Table: {} ===\n", current_table_name));

                        for row in &all_rows {
                            all_text.push_str(&row.join(","));
                            all_text.push('\n');
                        }

                        // Save table info
                        table_info.push(TableInfo {
                            name: current_table_name.clone(),
                        });

                        // Reset for next table
                        all_rows.clear();
                        current_table_name.clear();
                    }
                    _ => {}
                }
            }
            Ok(XmlEvent::Other(Event::Eof)) => break,
            Err(e) => {
                return Err(Error::ParseError(format!(
                    "Error parsing content.xml: {}",
                    e
                )));
            }
            _ => {}
        }
    }

    Ok((all_text, table_info))
}

/// Extract metadata from meta.xml
fn extract_metadata(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<Metadata> {
    let mut metadata = Metadata::new();

    // Try to read meta.xml
    let meta_result = archive.by_name("meta.xml");

    if let Ok(mut meta_file) = meta_result {
        let mut xml_content = String::new();
        if meta_file.read_to_string(&mut xml_content).is_ok() {
            parse_meta_properties(&xml_content, &mut metadata)?;
        }
    }

    Ok(metadata)
}

/// Parse meta properties XML
fn parse_meta_properties(xml_content: &str, metadata: &mut Metadata) -> Result<()> {
    let mut events = TextEvents::new(xml_content, true);

    let mut current_element = String::new();

    loop {
        match events.next() {
            Ok(XmlEvent::Other(Event::Start(ref e))) => {
                let name = e.name();
                let local_name_bytes = name.local_name();
                let local_name = local_name_bytes.as_ref();
                current_element = local_name.to_string();
            }
            Ok(XmlEvent::Text(content)) => {
                if !current_element.is_empty() {
                    let text = content.trim().to_string();

                    if !text.is_empty() {
                        match current_element.as_str() {
                            "title" => {
                                metadata.insert("title".to_string(), MetadataValue::Text(text));
                            }
                            "initial-creator" | "creator" => {
                                metadata.insert("author".to_string(), MetadataValue::Text(text));
                            }
                            "subject" => {
                                metadata.insert("subject".to_string(), MetadataValue::Text(text));
                            }
                            "description" => {
                                metadata
                                    .insert("description".to_string(), MetadataValue::Text(text));
                            }
                            "creation-date" => {
                                metadata
                                    .insert("creation_date".to_string(), MetadataValue::Text(text));
                            }
                            "date" => {
                                metadata
                                    .insert("modified_date".to_string(), MetadataValue::Text(text));
                            }
                            _ => {}
                        }
                    }
                }
            }
            Ok(XmlEvent::Other(Event::End(_))) => {
                current_element.clear();
            }
            Ok(XmlEvent::Other(Event::Eof)) => break,
            Err(e) => return Err(Error::ParseError(format!("Error parsing meta.xml: {}", e))),
            _ => {}
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supported_types() {
        let parser = OdsParser;
        let types = parser.supported_types();
        assert!(types.contains(&"application/vnd.oasis.opendocument.spreadsheet"));
        assert!(types.contains(&"application/ods"));
    }

    #[test]
    fn test_parser_name() {
        let parser = OdsParser;
        assert_eq!(parser.name(), "OdsParser");
    }

    /// content.xml with one table named "S" holding `rows`.
    fn sheet(rows: &str) -> String {
        format!(
            "<office:document-content><office:body><office:spreadsheet>\
             <table:table table:name=\"S\">{rows}</table:table>\
             </office:spreadsheet></office:body></office:document-content>"
        )
    }

    fn cell(text: &str) -> String {
        format!("<table:table-cell><text:p>{text}</text:p></table:table-cell>")
    }

    fn rows_of(xml: &str) -> Vec<String> {
        let (text, _) = parse_tables(xml).unwrap();
        text.lines().skip(1).map(str::to_string).collect()
    }

    #[test]
    fn trailing_repeated_empty_cells_add_no_columns() {
        // LibreOffice pads every row out to its last column this way.
        let xml = sheet(&format!(
            "<table:table-row>{}{}\
             <table:table-cell table:number-columns-repeated=\"1022\"/>\
             </table:table-row>",
            cell("a"),
            cell("b")
        ));
        assert_eq!(rows_of(&xml), ["a,b"]);
    }

    #[test]
    fn repeated_empty_cells_between_values_keep_positions() {
        let xml = sheet(&format!(
            "<table:table-row>{}\
             <table:table-cell table:number-columns-repeated=\"2\"/>{}\
             </table:table-row>",
            cell("a"),
            cell("b")
        ));
        assert_eq!(rows_of(&xml), ["a,,,b"]);
    }

    #[test]
    fn blank_rows_keep_their_place_and_trailing_blank_rows_are_dropped() {
        let blank = "<table:table-row>\
                     <table:table-cell table:number-columns-repeated=\"4\"/>\
                     </table:table-row>";
        let xml = sheet(&format!(
            "<table:table-row>{}</table:table-row>{blank}\
             <table:table-row>{}</table:table-row>{blank}{blank}",
            cell("a"),
            cell("b")
        ));
        assert_eq!(rows_of(&xml), ["a", "", "b"]);
    }

    #[test]
    fn repeated_cell_with_text_repeats_the_text() {
        let xml = sheet(
            "<table:table-row><table:table-cell table:number-columns-repeated=\"3\">\
             <text:p>x</text:p></table:table-cell></table:table-row>",
        );
        assert_eq!(rows_of(&xml), ["x,x,x"]);
    }

    #[test]
    fn huge_repeat_count_is_capped_at_the_column_limit() {
        let xml = sheet(&format!(
            "<table:table-row>\
             <table:table-cell table:number-columns-repeated=\"2147483647\"/>{}\
             </table:table-row>\
             <table:table-row><table:table-cell table:number-columns-repeated=\"2147483647\">\
             <text:p>y</text:p></table:table-cell></table:table-row>",
            cell("z")
        ));
        let rows = rows_of(&xml);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].split(',').count(), MAX_COLUMNS);
        assert!(rows[0].ends_with(",z"));
        assert_eq!(rows[1].split(',').count(), MAX_COLUMNS);
    }

    #[test]
    fn repetition_output_is_bounded_for_the_whole_document() {
        // 200 rows, each one 1 KB cell repeated to the column limit: 3.2 GB
        // if expanded in full, from about 220 KB of XML.
        let text = "w".repeat(1024);
        let row = format!(
            "<table:table-row><table:table-cell table:number-columns-repeated=\"16384\">\
             <text:p>{text}</text:p></table:table-cell></table:table-row>"
        );
        let xml = sheet(&row.repeat(200));
        let (out, _) = parse_tables(&xml).unwrap();
        assert!(out.len() <= MAX_REPEAT_OUTPUT + xml.len(), "{}", out.len());
        assert_eq!(out.lines().count(), 1 + 200);
    }
}
