//! XLSX (Excel) parser implementation

use crate::core::{Content, Error, ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::utils::security::{FileSizeLimits, validate_file_size, validate_zip_structure};
use calamine::{Data, DataRef, Reader, Sheets, open_workbook_auto_from_rs};
use std::io::Cursor;

/// Most cells an XLSX workbook may hold, counting the empty cells inside each
/// sheet's used range. Reading a sheet makes calamine build its full grid
/// (~32 bytes a cell), so two cells far apart (A1 and XFD1000) in a 1.5 KB
/// file ask for ~16 million cells; calamine's own cap is 100 million
/// (~3.2 GB). Same limit as [`super::MAX_XLS_CELLS`].
pub const MAX_XLSX_CELLS: usize = 10_000_000;

/// Parser for Microsoft Excel XLSX files
pub struct XlsxParser;

impl XlsxParser {
    /// Refuse a workbook whose sheets would need more than [`MAX_XLSX_CELLS`]
    /// cells, before any sheet's grid is built. Streams each sheet's cells
    /// (constant memory) and sizes the box around the non-empty ones, which
    /// is the grid calamine's `worksheet_range` builds. Workbooks calamine
    /// opened as another format are left to that format's limits.
    fn check_cell_limit(workbook: &mut Sheets<Cursor<Vec<u8>>>) -> Result<()> {
        let Sheets::Xlsx(xlsx) = workbook else {
            return Ok(());
        };
        let mut total: usize = 0;
        for name in xlsx.sheet_names() {
            // A sheet calamine can't read is skipped later too; nothing to size.
            let Ok(mut reader) = xlsx.worksheet_cells_reader(&name) else {
                continue;
            };
            let mut bounds: Option<((u32, u32), (u32, u32))> = None;
            while let Ok(Some(cell)) = reader.next_cell() {
                if matches!(cell.get_value(), DataRef::Empty) {
                    continue;
                }
                let (row, col) = cell.get_position();
                bounds = Some(match bounds {
                    None => ((row, col), (row, col)),
                    Some(((r0, c0), (r1, c1))) => {
                        ((r0.min(row), c0.min(col)), (r1.max(row), c1.max(col)))
                    }
                });
            }
            if let Some(((r0, c0), (r1, c1))) = bounds {
                let cells = (u64::from(r1 - r0) + 1) * (u64::from(c1 - c0) + 1);
                total = total.saturating_add(usize::try_from(cells).unwrap_or(usize::MAX));
            }
            if total > MAX_XLSX_CELLS {
                return Err(Error::ParseError(format!(
                    "XLSX workbook needs {total} cells, over the cell limit of {MAX_XLSX_CELLS}"
                )));
            }
        }
        Ok(())
    }

    /// Text of every sheet plus sheet metadata, reading each sheet's grid
    /// once.
    fn extract(workbook: &mut Sheets<Cursor<Vec<u8>>>) -> (String, Metadata) {
        let mut content = String::with_capacity(8192);
        let mut metadata = Metadata::new();
        let sheet_names = workbook.sheet_names().to_vec();

        metadata.insert(
            "sheet_count".to_string(),
            MetadataValue::Number(sheet_names.len() as i64),
        );
        metadata.insert(
            "sheet_names".to_string(),
            MetadataValue::Text(sheet_names.join(", ")),
        );

        let mut total_rows = 0;
        let mut max_columns = 0;

        for sheet_name in &sheet_names {
            if !content.is_empty() {
                content.push_str("\n\n");
            }
            content.push_str(&format!("=== Sheet: {} ===\n", sheet_name));

            let Ok(range) = workbook.worksheet_range(sheet_name) else {
                continue;
            };

            for row in range.rows() {
                let row_str = row
                    .iter()
                    .map(|cell| match cell {
                        Data::Empty => String::new(),
                        Data::String(s) => s.clone(),
                        Data::Float(f) => f.to_string(),
                        Data::Int(i) => i.to_string(),
                        Data::Bool(b) => b.to_string(),
                        Data::Error(e) => format!("#ERROR: {:?}", e),
                        Data::DateTime(dt) => dt.to_string(),
                        Data::DateTimeIso(dt) => dt.clone(),
                        Data::DurationIso(d) => d.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(",");

                content.push_str(&row_str);
                content.push('\n');
            }

            let (rows, cols) = range.get_size();
            total_rows += rows;
            max_columns = max_columns.max(cols);
            metadata.insert(
                format!("sheet_{}_rows", sheet_name),
                MetadataValue::Number(rows as i64),
            );
            metadata.insert(
                format!("sheet_{}_columns", sheet_name),
                MetadataValue::Number(cols as i64),
            );
        }

        metadata.insert(
            "total_rows".to_string(),
            MetadataValue::Number(total_rows as i64),
        );
        metadata.insert(
            "max_columns".to_string(),
            MetadataValue::Number(max_columns as i64),
        );

        (content, metadata)
    }
}

impl Parser for XlsxParser {
    fn name(&self) -> &str {
        "XlsxParser"
    }

    fn supported_types(&self) -> &[&str] {
        &[
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "application/xlsx",
        ]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        // Validate file size
        validate_file_size(data, FileSizeLimits::XLSX, "XLSX")?;

        // Validate ZIP structure and check for ZIP bombs
        validate_zip_structure(data, Some(&["[Content_Types].xml"]))?;

        // Create a cursor from the data
        let cursor = Cursor::new(data.to_vec());

        // Try to open the workbook
        let mut workbook = open_workbook_auto_from_rs(cursor).map_err(|e| {
            let error_msg = e.to_string();
            if error_msg.contains("password") || error_msg.contains("encrypted") {
                Error::ParseError("File is password-protected or encrypted".to_string())
            } else if error_msg.contains("corrupt") || error_msg.contains("invalid") {
                Error::CorruptedFile(format!("Corrupted XLSX file: {}", error_msg))
            } else {
                Error::ParseError(format!("Failed to parse XLSX: {}", error_msg))
            }
        })?;

        Self::check_cell_limit(&mut workbook)?;

        let (content_text, metadata) = Self::extract(&mut workbook);

        Ok(ExtractionResult {
            mime_type: mime_type.to_string(),
            content: Content::Text(content_text),
            metadata,
            detection_confidence: 0.95,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supported_types() {
        let parser = XlsxParser;
        let types = parser.supported_types();
        assert!(
            types.contains(&"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
        );
        assert!(types.contains(&"application/xlsx"));
    }

    #[test]
    fn test_parser_name() {
        let parser = XlsxParser;
        assert_eq!(parser.name(), "XlsxParser");
    }

    #[test]
    fn test_error_handling_invalid_data() {
        let parser = XlsxParser;
        let invalid_data = b"This is not an XLSX file";
        let result = parser.parse(
            invalid_data,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        );

        // Should return an error for invalid data
        assert!(result.is_err(), "Expected error for invalid XLSX data");
    }

    #[test]
    fn test_error_handling_empty_data() {
        let parser = XlsxParser;
        let empty_data = b"";
        let result = parser.parse(
            empty_data,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        );

        // Should return an error for empty data
        assert!(result.is_err(), "Expected error for empty XLSX data");
    }
}
