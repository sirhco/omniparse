//! RTF parser for extracting plain text from Rich Text Format documents

use crate::core::{Content, Error, ExtractionResult, Metadata, MetadataValue, Result};
use crate::parsers::Parser;
use crate::utils::security::{FileSizeLimits, validate_file_size};
use encoding_rs::{Encoding, WINDOWS_1252};

/// Parser for RTF (Rich Text Format) documents
pub struct RtfParser;

/// Extracted text under construction. Runs of `\'XX` bytes are collected
/// and decoded together, because one character can take several bytes in
/// code pages such as Big5 or Shift_JIS.
struct TextBuilder {
    text: String,
    bytes: Vec<u8>,
    encoding: &'static Encoding,
    /// The first half of a surrogate pair written as two `\uN` words.
    high_surrogate: Option<u16>,
}

impl TextBuilder {
    fn new(encoding: &'static Encoding) -> Self {
        Self {
            text: String::new(),
            bytes: Vec::new(),
            encoding,
            high_surrogate: None,
        }
    }

    fn flush_bytes(&mut self) {
        if !self.bytes.is_empty() {
            let (decoded, _) = self.encoding.decode_without_bom_handling(&self.bytes);
            self.text.push_str(&decoded);
            self.bytes.clear();
        }
    }

    fn push(&mut self, c: char) {
        self.flush_bytes();
        self.high_surrogate = None;
        self.text.push(c);
    }

    fn push_byte(&mut self, byte: u8) {
        self.high_surrogate = None;
        self.bytes.push(byte);
    }

    /// One UTF-16 code unit from `\uN`. An unpaired surrogate is dropped.
    fn push_utf16(&mut self, unit: u16) {
        self.flush_bytes();
        match unit {
            0xD800..=0xDBFF => self.high_surrogate = Some(unit),
            0xDC00..=0xDFFF => {
                if let Some(high) = self.high_surrogate.take()
                    && let Some(c) = char::decode_utf16([high, unit]).next().and_then(|r| r.ok())
                {
                    self.text.push(c);
                }
            }
            _ => {
                self.high_surrogate = None;
                if let Some(c) = char::from_u32(unit.into()) {
                    self.text.push(c);
                }
            }
        }
    }

    fn finish(mut self) -> String {
        self.flush_bytes();
        self.text
    }
}

impl RtfParser {
    /// Strip RTF control words and extract plain text
    fn strip_control_words(rtf: &str) -> String {
        let mut out = TextBuilder::new(Self::code_page(rtf));
        let mut chars = rtf.chars().peekable();
        let mut brace_depth = 0;
        let mut skip_depth = Vec::new(); // Track depths where we should skip
        // `\ucN` (fallback characters after each `\uN`) is scoped to its group.
        let mut uc_stack: Vec<usize> = vec![1];
        // Fallback characters still to drop after the last `\uN`.
        let mut fallback = 0usize;

        while let Some(ch) = chars.next() {
            match ch {
                '{' => {
                    brace_depth += 1;
                    uc_stack.push(uc_stack.last().copied().unwrap_or(1));
                    fallback = 0;
                    // Check if this is a group we should skip
                    if let Some(&'\\') = chars.peek() {
                        let mut temp_chars = chars.clone();
                        temp_chars.next(); // skip '\'

                        // Check for various groups to skip
                        let next_word = Self::peek_control_word(&mut temp_chars);
                        match next_word.as_str() {
                            "*" | "info" | "fonttbl" | "colortbl" | "stylesheet" | "title"
                            | "author" | "subject" | "creatim" => {
                                skip_depth.push(brace_depth);
                            }
                            _ => {}
                        }
                    }
                }
                '}' => {
                    // Check if we're exiting a skip group
                    if let Some(&depth) = skip_depth.last()
                        && depth == brace_depth
                    {
                        skip_depth.pop();
                    }

                    if brace_depth > 0 {
                        brace_depth -= 1;
                    }
                    if uc_stack.len() > 1 {
                        uc_stack.pop();
                    }
                    fallback = 0;
                }
                '\\' => {
                    if !skip_depth.is_empty() {
                        // An escaped brace must not change the group depth.
                        if matches!(chars.peek(), Some('\\' | '{' | '}')) {
                            chars.next();
                        }
                        continue;
                    }
                    let Some(&next_ch) = chars.peek() else {
                        break;
                    };
                    match next_ch {
                        '\'' => {
                            // A byte in the document's code page: \'XX
                            chars.next();
                            let hex: String = chars.by_ref().take(2).collect();
                            if hex.len() == 2
                                && let Ok(byte) = u8::from_str_radix(&hex, 16)
                            {
                                if fallback > 0 {
                                    fallback -= 1;
                                } else {
                                    out.push_byte(byte);
                                }
                            }
                        }
                        '\\' | '{' | '}' => {
                            // Escaped special characters
                            chars.next();
                            if fallback > 0 {
                                fallback -= 1;
                            } else {
                                out.push(next_ch);
                            }
                        }
                        '~' => {
                            chars.next();
                            out.push('\u{a0}'); // non-breaking space
                        }
                        '_' => {
                            chars.next();
                            out.push('\u{2011}'); // non-breaking hyphen
                        }
                        c if c.is_ascii_alphabetic() => {
                            // A control word: letters, then an optional
                            // signed number, then an optional space.
                            let mut word = String::new();
                            while let Some(&c) = chars.peek() {
                                if c.is_ascii_alphabetic() {
                                    word.push(c);
                                    chars.next();
                                } else {
                                    break;
                                }
                            }
                            let mut param = String::new();
                            if chars.peek() == Some(&'-') {
                                param.push('-');
                                chars.next();
                            }
                            while let Some(&c) = chars.peek() {
                                if c.is_ascii_digit() {
                                    param.push(c);
                                    chars.next();
                                } else {
                                    break;
                                }
                            }
                            if chars.peek() == Some(&' ') {
                                chars.next();
                            }
                            let param: Option<i32> = param.parse().ok();

                            match word.as_str() {
                                "par" | "line" => out.push('\n'),
                                "tab" => out.push('\t'),
                                "lquote" => out.push('\u{2018}'),
                                "rquote" => out.push('\u{2019}'),
                                "ldblquote" => out.push('\u{201c}'),
                                "rdblquote" => out.push('\u{201d}'),
                                "emdash" => out.push('\u{2014}'),
                                "endash" => out.push('\u{2013}'),
                                "bullet" => out.push('\u{2022}'),
                                "uc" => {
                                    if let (Some(n), Some(top)) = (param, uc_stack.last_mut()) {
                                        *top = usize::try_from(n).unwrap_or(0);
                                    }
                                }
                                "u" => {
                                    if let Some(n) = param {
                                        // Values above 32767 are written as
                                        // negative 16-bit numbers.
                                        out.push_utf16(n as u16);
                                        fallback = uc_stack.last().copied().unwrap_or(1);
                                    }
                                }
                                _ => {}
                            }
                        }
                        _ => {
                            // Any other control symbol (\*, \-, \| and the
                            // like, or \ before a line break) adds no text.
                            chars.next();
                        }
                    }
                }
                _ if skip_depth.is_empty() && brace_depth > 0
                    // Regular text character
                    && ch != '\r' && ch != '\n' =>
                {
                    if fallback > 0 {
                        fallback -= 1;
                    } else {
                        out.push(ch);
                    }
                }
                _ => {}
            }
        }

        out.finish().trim().to_string()
    }

    /// The encoding of `\'XX` bytes, from `\ansicpgN`; Windows-1252 when the
    /// document does not say or names a code page we cannot decode.
    fn code_page(rtf: &str) -> &'static Encoding {
        rtf.find("\\ansicpg")
            .map(|at| &rtf[at + "\\ansicpg".len()..])
            .and_then(|rest| {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                digits.parse::<u16>().ok()
            })
            .and_then(codepage::to_encoding)
            .unwrap_or(WINDOWS_1252)
    }

    /// Peek at the next control word without consuming characters
    fn peek_control_word(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
        let mut word = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_alphanumeric() || c == '*' {
                word.push(c);
                chars.next();
            } else {
                break;
            }
        }
        word
    }

    /// Extract metadata from RTF document
    fn extract_metadata(rtf: &str) -> Metadata {
        let mut metadata = Metadata::new();

        // Extract RTF version
        if let Some(version_pos) = rtf.find(r"{\rtf") {
            let version_str = &rtf[version_pos + 5..];
            if let Some(first_char) = version_str.chars().next()
                && first_char.is_numeric()
            {
                metadata.insert(
                    "rtf_version".to_string(),
                    MetadataValue::Text(first_char.to_string()),
                );
            }
        }

        // Extract info group metadata
        if let Some(info_start) = rtf.find(r"{\info") {
            let info_section = &rtf[info_start..];

            // Find the end of the info group (matching closing brace)
            let mut brace_count = 0;
            let mut info_end = 0;
            for (i, ch) in info_section.char_indices() {
                match ch {
                    '{' => brace_count += 1,
                    '}' => {
                        brace_count -= 1;
                        if brace_count == 0 {
                            info_end = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }

            if info_end > 0 {
                let info_content = &info_section[..info_end];

                // Extract title
                if let Some(title) = Self::extract_info_field(info_content, "title") {
                    metadata.insert("title".to_string(), MetadataValue::Text(title));
                }

                // Extract author
                if let Some(author) = Self::extract_info_field(info_content, "author") {
                    metadata.insert("author".to_string(), MetadataValue::Text(author));
                }

                // Extract subject
                if let Some(subject) = Self::extract_info_field(info_content, "subject") {
                    metadata.insert("subject".to_string(), MetadataValue::Text(subject));
                }

                // Extract creation date
                if let Some(creatim_start) = info_content.find(r"{\creatim") {
                    let creatim_section = &info_content[creatim_start..];
                    if let Some(date) = Self::extract_rtf_date(creatim_section) {
                        metadata.insert("creation_date".to_string(), MetadataValue::Text(date));
                    }
                }
            }
        }

        // Extract character encoding (default to Windows-1252 for RTF)
        metadata.insert(
            "encoding".to_string(),
            MetadataValue::Text("Windows-1252".to_string()),
        );

        metadata
    }

    /// Extract a field from the info group
    fn extract_info_field(info_content: &str, field_name: &str) -> Option<String> {
        let pattern = format!(r"{{\{}", field_name);
        if let Some(field_start) = info_content.find(&pattern) {
            let field_section = &info_content[field_start + pattern.len()..];

            // Find the closing brace
            let mut brace_count = 1;
            let mut field_end = 0;
            for (i, ch) in field_section.char_indices() {
                match ch {
                    '{' => brace_count += 1,
                    '}' => {
                        brace_count -= 1;
                        if brace_count == 0 {
                            field_end = i;
                            break;
                        }
                    }
                    _ => {}
                }
            }

            if field_end > 0 {
                let field_value = &field_section[..field_end].trim();
                // Strip any remaining control words from the field value
                let cleaned = Self::strip_control_words(&format!("{{\\rtf1 {}}}", field_value));
                if !cleaned.is_empty() {
                    return Some(cleaned);
                }
            }
        }
        None
    }

    /// Extract RTF date from creatim group
    fn extract_rtf_date(creatim_section: &str) -> Option<String> {
        // RTF dates are in format: {\creatim\yr2024\mo1\dy15\hr10\min30}
        let mut year = None;
        let mut month = None;
        let mut day = None;

        // Extract year
        if let Some(yr_pos) = creatim_section.find(r"\yr") {
            let yr_str = &creatim_section[yr_pos + 3..];
            if let Some(num_end) = yr_str.find(|c: char| !c.is_numeric())
                && let Ok(y) = yr_str[..num_end].parse::<i32>()
            {
                year = Some(y);
            }
        }

        // Extract month
        if let Some(mo_pos) = creatim_section.find(r"\mo") {
            let mo_str = &creatim_section[mo_pos + 3..];
            if let Some(num_end) = mo_str.find(|c: char| !c.is_numeric())
                && let Ok(m) = mo_str[..num_end].parse::<u32>()
            {
                month = Some(m);
            }
        }

        // Extract day
        if let Some(dy_pos) = creatim_section.find(r"\dy") {
            let dy_str = &creatim_section[dy_pos + 3..];
            if let Some(num_end) = dy_str.find(|c: char| !c.is_numeric())
                && let Ok(d) = dy_str[..num_end].parse::<u32>()
            {
                day = Some(d);
            }
        }

        // Format date if we have all components
        if let (Some(y), Some(m), Some(d)) = (year, month, day) {
            return Some(format!("{:04}-{:02}-{:02}", y, m, d));
        }

        None
    }
}

impl Parser for RtfParser {
    fn name(&self) -> &str {
        "RtfParser"
    }

    fn supported_types(&self) -> &[&str] {
        &["application/rtf"]
    }

    fn parse(&self, data: &[u8], mime_type: &str) -> Result<ExtractionResult> {
        // Validate file size
        validate_file_size(data, FileSizeLimits::RTF, "RTF")?;

        // Convert to string
        let rtf_content = String::from_utf8_lossy(data);

        // Validate RTF header
        if !rtf_content.starts_with(r"{\rtf1") && !rtf_content.starts_with(r"{\rtf") {
            return Err(Error::ParseError("Invalid RTF header".to_string()));
        }

        // Extract metadata
        let metadata = Self::extract_metadata(&rtf_content);

        // Strip control words to get plain text
        let plain_text = Self::strip_control_words(&rtf_content);

        Ok(ExtractionResult {
            mime_type: mime_type.to_string(),
            content: Content::Text(plain_text),
            metadata,
            detection_confidence: 0.90,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_meta(r: &ExtractionResult, key: &str) -> Option<String> {
        match r.metadata.get(key) {
            Some(MetadataValue::Text(t)) => Some(t.clone()),
            _ => None,
        }
    }

    fn text_of(rtf: &[u8]) -> String {
        match RtfParser.parse(rtf, "application/rtf").unwrap().content {
            Content::Text(t) => t,
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn hex_escapes_use_windows_1252_by_default() {
        assert_eq!(
            text_of(b"{\\rtf1\\ansi other people\\'92s caf\\'e9 \\'80 5}"),
            "other people\u{2019}s caf\u{e9} \u{20ac} 5"
        );
    }

    #[test]
    fn hex_escapes_use_the_declared_code_page() {
        // Big5 (code page 950): A4 A4 A4 E5 is "中文".
        assert_eq!(
            text_of(b"{\\rtf1\\ansi\\ansicpg950 \\'a4\\'a4\\'a4\\'e5 test}"),
            "\u{4e2d}\u{6587} test"
        );
    }

    #[test]
    fn unicode_escapes_replace_their_fallback() {
        // \\uc1 (the default): one fallback character follows each \\u.
        assert_eq!(text_of(b"{\\rtf1 caf\\u233?s}"), "caf\u{e9}s");
        // \\uc2 with \\'xx fallbacks; a negative \\u is above U+7FFF.
        assert_eq!(text_of(b"{\\rtf1\\uc2 \\u-3913\\'a4\\'a4 x}"), "\u{f0b7} x");
        // A character outside the BMP, as a surrogate pair.
        assert_eq!(text_of(b"{\\rtf1 \\u-10179?\\u-8704? ok}"), "\u{1f600} ok");
    }

    #[test]
    fn symbol_control_words_become_characters() {
        assert_eq!(
            text_of(b"{\\rtf1 \\lquote a\\rquote  \\ldblquote b\\rdblquote  c\\emdash d\\endash e \\bullet  f\\~g\\-h\\_i}"),
            "\u{2018}a\u{2019} \u{201c}b\u{201d} c\u{2014}d\u{2013}e \u{2022} f\u{a0}gh\u{2011}i"
        );
    }

    #[test]
    fn info_fields_with_non_ascii_text_are_extracted_whole() {
        let rtf = "{\\rtf1\\ansi{\\info{\\title Caf\u{e9} Men\u{fc}}{\\author Zo\u{eb} \u{d8}rsted}}\n\
                   Body}";
        let r = RtfParser.parse(rtf.as_bytes(), "application/rtf").unwrap();
        assert_eq!(
            text_meta(&r, "title").as_deref(),
            Some("Caf\u{e9} Men\u{fc}")
        );
        assert_eq!(
            text_meta(&r, "author").as_deref(),
            Some("Zo\u{eb} \u{d8}rsted")
        );
    }

    /// Input found by the `rtf` fuzz target: invalid UTF-8 inside `{\\info}`
    /// made the parser slice a string inside a character and panic.
    #[test]
    fn info_group_with_invalid_utf8_does_not_panic() {
        const HEX: &str = "7b5c727466315c616e73695c64656666300a7b5c666f6e7474626c7b5c66302054696d6573204e657720526f6d616e3b7d7d0a7b5c696e666f7b5c86968b939adfac9e6d706c652052544620446f63756d656e747d7b5c6175f8ffffffffffff7f74686f72205465737420417574686f727d84a37375626a6563742046697874757265205320446f63756d656e747d2e7b5c617574686f72205465736573204e652120526f6d616e3b7d7d0a7b5c696e666f7b5c7469746c652053616d706c74200a";
        let data: Vec<u8> = (0..HEX.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&HEX[i..i + 2], 16).unwrap())
            .collect();
        let _ = RtfParser.parse(&data, "application/rtf");
    }

    #[test]
    fn test_rtf_parser_name() {
        let parser = RtfParser;
        assert_eq!(parser.name(), "RtfParser");
    }

    #[test]
    fn test_rtf_parser_supported_types() {
        let parser = RtfParser;
        assert_eq!(parser.supported_types(), &["application/rtf"]);
    }
}
