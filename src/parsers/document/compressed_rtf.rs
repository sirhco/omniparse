//! Compressed RTF ([MS-OXRTFCP]), the format of an Outlook message's
//! `PidTagRtfCompressed` (0x1009) property.
//!
//! The stream starts with a 16-byte header: `COMPSIZE` (bytes after this
//! field), `RAWSIZE` (decompressed size), `COMPTYPE` and `CRC`, all
//! little-endian `u32`s. `COMPTYPE` is either `MELA` (the RTF follows
//! uncompressed) or `LZFu` (LZ77-style compression against a 4096-byte
//! circular dictionary that starts out holding [`DICTIONARY_PREFIX`]).
//!
//! The CRC is not checked: a mismatch would only mean that the text could be
//! damaged, and partly damaged text is still worth extracting.

const HEADER_LEN: usize = 16;
const COMPRESSED: u32 = u32::from_le_bytes(*b"LZFu");
const UNCOMPRESSED: u32 = u32::from_le_bytes(*b"MELA");
const DICTIONARY_LEN: usize = 4096;

/// The dictionary's initial contents ([MS-OXRTFCP] 2.1.3.1.1).
const DICTIONARY_PREFIX: &[u8] = b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}\
{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \\fdecor MS Sans SerifSymbolArialTimes New RomanCourier\
{\\colortbl\\red0\\green0\\blue0\r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";

/// Why a compressed RTF stream could not be decompressed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RtfError {
    /// Shorter than the 16-byte header.
    TooShort,
    /// `COMPTYPE` is neither `LZFu` nor `MELA`.
    UnknownType(u32),
    /// The decompressed size exceeds the caller's limit.
    TooLarge,
    /// A reference points before the start of the data, or the stream ends
    /// in the middle of a token.
    Malformed,
}

/// Decompress a `PidTagRtfCompressed` value into RTF bytes, producing at most
/// `limit` bytes.
pub(crate) fn decompress(data: &[u8], limit: usize) -> Result<Vec<u8>, RtfError> {
    let header = data.get(..HEADER_LEN).ok_or(RtfError::TooShort)?;
    let word = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
    let raw_size = word(4) as usize;
    let body = &data[HEADER_LEN..];
    match word(8) {
        UNCOMPRESSED => {
            if raw_size > limit {
                return Err(RtfError::TooLarge);
            }
            Ok(body[..raw_size.min(body.len())].to_vec())
        }
        COMPRESSED => {
            if raw_size > limit {
                return Err(RtfError::TooLarge);
            }
            inflate(body, raw_size)
        }
        other => Err(RtfError::UnknownType(other)),
    }
}

/// Decode LZFu tokens until the end marker, the end of the input, or
/// `raw_size` bytes of output.
fn inflate(input: &[u8], raw_size: usize) -> Result<Vec<u8>, RtfError> {
    let mut dictionary = [0u8; DICTIONARY_LEN];
    dictionary[..DICTIONARY_PREFIX.len()].copy_from_slice(DICTIONARY_PREFIX);
    let mut write = DICTIONARY_PREFIX.len();
    // RAWSIZE is untrusted; LZFu expands at most about 8 times.
    let mut out = Vec::with_capacity(raw_size.min(input.len().saturating_mul(8)));
    let mut pos = 0;

    while pos < input.len() && out.len() < raw_size {
        let control = input[pos];
        pos += 1;
        for bit in 0..8 {
            if out.len() >= raw_size || pos >= input.len() {
                break;
            }
            if control & (1 << bit) == 0 {
                // A literal byte.
                let byte = input[pos];
                pos += 1;
                out.push(byte);
                dictionary[write] = byte;
                write = (write + 1) % DICTIONARY_LEN;
                continue;
            }
            // A reference: 12-bit dictionary offset, 4-bit length - 2.
            let pair = input.get(pos..pos + 2).ok_or(RtfError::Malformed)?;
            pos += 2;
            let token = u16::from_be_bytes([pair[0], pair[1]]) as usize;
            let offset = token >> 4;
            let length = (token & 0x0F) + 2;
            if offset == write {
                // The end marker.
                return Ok(out);
            }
            for i in 0..length {
                if out.len() >= raw_size {
                    break;
                }
                let byte = dictionary[(offset + i) % DICTIONARY_LEN];
                out.push(byte);
                dictionary[write] = byte;
                write = (write + 1) % DICTIONARY_LEN;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod test_support {
    //! A greedy LZFu compressor, for building fixtures and round-trip tests.

    use super::*;

    /// Compress `rtf` as a complete `PidTagRtfCompressed` value.
    pub(crate) fn compress(rtf: &[u8]) -> Vec<u8> {
        let mut dictionary = [0u8; DICTIONARY_LEN];
        dictionary[..DICTIONARY_PREFIX.len()].copy_from_slice(DICTIONARY_PREFIX);
        // How much of the dictionary holds real data, so matches never read
        // unwritten slots.
        let mut filled = DICTIONARY_PREFIX.len();
        let mut write = DICTIONARY_PREFIX.len();
        let mut body = Vec::new();
        let mut pos = 0;
        let mut done = false;

        while !done {
            let control_at = body.len();
            body.push(0u8);
            for bit in 0..8 {
                if pos >= rtf.len() {
                    // The end marker: a reference to the write position.
                    body[control_at] |= 1 << bit;
                    body.extend_from_slice(&((write as u16) << 4).to_be_bytes());
                    done = true;
                    break;
                }
                let (offset, length) = longest_match(&dictionary, filled, write, &rtf[pos..]);
                if length >= 2 {
                    body[control_at] |= 1 << bit;
                    let token = ((offset as u16) << 4) | (length as u16 - 2);
                    body.extend_from_slice(&token.to_be_bytes());
                } else {
                    body.push(rtf[pos]);
                }
                let take = length.max(1);
                for &byte in &rtf[pos..pos + take] {
                    dictionary[write] = byte;
                    write = (write + 1) % DICTIONARY_LEN;
                    filled = (filled + 1).min(DICTIONARY_LEN);
                }
                pos += take;
            }
        }

        let mut out = Vec::with_capacity(HEADER_LEN + body.len());
        out.extend_from_slice(&((body.len() + 12) as u32).to_le_bytes());
        out.extend_from_slice(&(rtf.len() as u32).to_le_bytes());
        out.extend_from_slice(&COMPRESSED.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend(body);
        out
    }

    /// The longest dictionary match for the start of `rest` (at most 17
    /// bytes), as (offset, length). A match may not start at `write`,
    /// which would read as the end marker, nor overlap the bytes it is
    /// about to write.
    fn longest_match(
        dictionary: &[u8; DICTIONARY_LEN],
        filled: usize,
        write: usize,
        rest: &[u8],
    ) -> (usize, usize) {
        let max = rest.len().min(17);
        let mut best = (0, 0);
        for start in 0..filled {
            if start == write {
                continue;
            }
            let mut length = 0;
            while length < max {
                let at = (start + length) % DICTIONARY_LEN;
                // Stay clear of the slots this token itself overwrites.
                let distance = (at + DICTIONARY_LEN - write) % DICTIONARY_LEN;
                if distance < length + 1 || dictionary[at] != rest[length] {
                    break;
                }
                length += 1;
            }
            if length > best.1 {
                best = (start, length);
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::compress;
    use super::*;

    /// The worked example in [MS-OXRTFCP] 3.1.1.
    #[test]
    fn decompresses_the_specification_example() {
        let data = [
            0x2d, 0x00, 0x00, 0x00, 0x2b, 0x00, 0x00, 0x00, 0x4c, 0x5a, 0x46, 0x75, 0xf1, 0xc5,
            0xc7, 0xa7, 0x03, 0x00, 0x0a, 0x00, 0x72, 0x63, 0x70, 0x67, 0x31, 0x32, 0x35, 0x42,
            0x32, 0x0a, 0xf3, 0x20, 0x68, 0x65, 0x6c, 0x09, 0x00, 0x20, 0x62, 0x77, 0x05, 0xb0,
            0x6c, 0x64, 0x7d, 0x0a, 0x80, 0x0f, 0xa0,
        ];
        let rtf = decompress(&data, 1 << 20).unwrap();
        assert_eq!(rtf, b"{\\rtf1\\ansi\\ansicpg1252\\pard hello world}\r\n");
    }

    /// [MS-OXRTFCP] 3.1.2: a run that repeats while it is being written.
    #[test]
    fn decompresses_the_overlapping_reference_example() {
        let data = [
            0x1a, 0x00, 0x00, 0x00, 0x1c, 0x00, 0x00, 0x00, 0x4c, 0x5a, 0x46, 0x75, 0xe2, 0xd4,
            0x4b, 0x51, 0x41, 0x00, 0x04, 0x20, 0x57, 0x58, 0x59, 0x5a, 0x0d, 0x6e, 0x7d, 0x01,
            0x0e, 0xb0,
        ];
        let rtf = decompress(&data, 1 << 20).unwrap();
        assert_eq!(rtf, b"{\\rtf1 WXYZWXYZWXYZWXYZWXYZ}");
    }

    #[test]
    fn reads_uncompressed_mela() {
        let rtf = b"{\\rtf1 plain}";
        let mut data = Vec::new();
        data.extend_from_slice(&((rtf.len() + 12) as u32).to_le_bytes());
        data.extend_from_slice(&(rtf.len() as u32).to_le_bytes());
        data.extend_from_slice(b"MELA");
        data.extend_from_slice(&[0; 4]);
        data.extend_from_slice(rtf);
        assert_eq!(decompress(&data, 1 << 20).unwrap(), rtf);
    }

    #[test]
    fn round_trips_through_the_test_compressor() {
        let samples: [&[u8]; 4] = [
            b"",
            b"{\\rtf1\\ansi\\ansicpg1252\\deff0 Hello, world.\\par}",
            &b"{\\rtf1 abcabcabcabcabcabcabcabcabcabcabc}".repeat(3),
            &(0..=255u8).cycle().take(10_000).collect::<Vec<_>>(),
        ];
        for rtf in samples {
            let packed = compress(rtf);
            assert_eq!(decompress(&packed, 1 << 20).unwrap(), rtf);
        }
    }

    #[test]
    fn refuses_bad_input() {
        assert_eq!(decompress(b"short", 100), Err(RtfError::TooShort));
        let mut data = compress(b"{\\rtf1 x}");
        data[8..12].copy_from_slice(b"ZZZZ");
        assert!(matches!(
            decompress(&data, 100),
            Err(RtfError::UnknownType(_))
        ));
        let data = compress(&[b'a'; 1000]);
        assert_eq!(decompress(&data, 999), Err(RtfError::TooLarge));
        // A control byte announcing a reference, then only one of its two
        // bytes, before the declared 10 bytes of output.
        let mut data = Vec::new();
        data.extend_from_slice(&14u32.to_le_bytes());
        data.extend_from_slice(&10u32.to_le_bytes());
        data.extend_from_slice(b"LZFu");
        data.extend_from_slice(&[0; 4]);
        data.extend_from_slice(&[0x01, 0x00]);
        assert_eq!(decompress(&data, 100), Err(RtfError::Malformed));
    }
}
