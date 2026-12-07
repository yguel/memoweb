//! Reader for Chromium's `base::Pickle` serialisation.
//!
//! A pickle is a little-endian byte stream in which every field is padded to a
//! four-byte boundary. Chromium writes a `uint32` payload length first, then
//! the fields themselves. Strings come in two flavours: a byte count followed
//! by UTF-8, or a character count followed by UTF-16.
//!
//! Only the readers needed to decode a session file are implemented. The
//! format is an internal Chromium detail and may change between releases, so
//! every accessor returns an error instead of panicking on malformed input.

use super::SnssError;

/// Cursor over a pickle payload.
#[derive(Debug, Clone)]
pub struct PickleReader<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> PickleReader<'a> {
    /// Read a pickle that still carries its `uint32` payload-length header.
    ///
    /// This is the shape stored in a session command: Chromium copies the
    /// whole pickle, header included, into the command's content.
    pub fn with_header(content: &'a [u8]) -> Result<Self, SnssError> {
        if content.len() < 4 {
            return Err(SnssError::Truncated {
                needed: 4,
                available: content.len(),
            });
        }
        let declared =
            u32::from_le_bytes([content[0], content[1], content[2], content[3]]) as usize;
        let body = &content[4..];
        // Trust the shorter of the two lengths: a truncated command is common
        // because Chromium caps a command's size at 64 KiB.
        let end = declared.min(body.len());
        return Ok(Self {
            data: &body[..end],
            offset: 0,
        });
    }

    /// Read a payload with no length header, for raw struct commands.
    pub fn without_header(content: &'a [u8]) -> Self {
        return Self {
            data: content,
            offset: 0,
        };
    }

    /// Bytes not consumed yet.
    pub fn remaining(&self) -> usize {
        return self.data.len().saturating_sub(self.offset);
    }

    /// Whether the whole payload has been consumed.
    pub fn is_empty(&self) -> bool {
        return self.remaining() == 0;
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], SnssError> {
        if self.remaining() < len {
            return Err(SnssError::Truncated {
                needed: len,
                available: self.remaining(),
            });
        }
        let slice = &self.data[self.offset..self.offset + len];
        self.offset += len;
        return Ok(slice);
    }

    /// Skip padding so the cursor sits on a four-byte boundary.
    fn align(&mut self) {
        let misaligned = self.offset % 4;
        if misaligned != 0 {
            self.offset = (self.offset + (4 - misaligned)).min(self.data.len());
        }
    }

    /// Read a signed 32-bit integer.
    pub fn read_i32(&mut self) -> Result<i32, SnssError> {
        let b = self.take(4)?;
        return Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    }

    /// Read a signed 64-bit integer. Chromium aligns these to four bytes.
    pub fn read_i64(&mut self) -> Result<i64, SnssError> {
        let b = self.take(8)?;
        return Ok(i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]));
    }

    /// Read a boolean, stored as a 32-bit integer.
    pub fn read_bool(&mut self) -> Result<bool, SnssError> {
        return Ok(self.read_i32()? != 0);
    }

    /// Read a UTF-8 string: byte count, bytes, then padding.
    ///
    /// Invalid byte sequences are replaced rather than rejected: a damaged
    /// title should not cost us the rest of the session.
    pub fn read_string(&mut self) -> Result<String, SnssError> {
        let len = self.read_i32()?;
        let len = usize::try_from(len).map_err(|_| return SnssError::BadLength(len as i64))?;
        let bytes = self.take(len)?;
        self.align();
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }

    /// Read a UTF-16 string: character count, code units, then padding.
    pub fn read_string16(&mut self) -> Result<String, SnssError> {
        let chars = self.read_i32()?;
        let chars =
            usize::try_from(chars).map_err(|_| return SnssError::BadLength(chars as i64))?;
        let byte_len = chars
            .checked_mul(2)
            .ok_or(SnssError::BadLength(chars as i64))?;
        let bytes = self.take(byte_len)?;
        self.align();
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| return u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16_lossy(&units));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snss::builder::PickleWriter;

    #[test]
    fn reads_integers_and_strings_round_trip() {
        let mut w = PickleWriter::new();
        w.i32(42)
            .string("https://example.org/a")
            .string16("Héllo ⚙");
        let bytes = w.finish();

        let mut r = PickleReader::with_header(&bytes).unwrap();
        assert_eq!(r.read_i32().unwrap(), 42);
        assert_eq!(r.read_string().unwrap(), "https://example.org/a");
        assert_eq!(r.read_string16().unwrap(), "Héllo ⚙");
        assert!(r.is_empty());
    }

    #[test]
    fn alignment_is_respected_for_odd_lengths() {
        // "abc" is three bytes and must be followed by one padding byte.
        let mut w = PickleWriter::new();
        w.string("abc").i32(7);
        let bytes = w.finish();

        let mut r = PickleReader::with_header(&bytes).unwrap();
        assert_eq!(r.read_string().unwrap(), "abc");
        assert_eq!(r.read_i32().unwrap(), 7);
    }

    #[test]
    fn booleans_are_stored_as_integers() {
        let mut w = PickleWriter::new();
        w.bool(true).bool(false);
        let bytes = w.finish();

        let mut r = PickleReader::with_header(&bytes).unwrap();
        assert!(r.read_bool().unwrap());
        assert!(!r.read_bool().unwrap());
    }

    #[test]
    fn truncated_payload_is_an_error_not_a_panic() {
        let mut w = PickleWriter::new();
        w.string("https://example.org/very/long/path");
        let bytes = w.finish();
        // Chop the payload, as Chromium does when a command exceeds its cap.
        let cut = &bytes[..bytes.len() - 10];

        let mut r = PickleReader::with_header(cut).unwrap();
        assert!(matches!(r.read_string(), Err(SnssError::Truncated { .. })));
    }

    #[test]
    fn negative_string_length_is_rejected() {
        let mut body = (-5i32).to_le_bytes().to_vec();
        body.extend_from_slice(&[0; 8]);
        let mut content = (body.len() as u32).to_le_bytes().to_vec();
        content.extend_from_slice(&body);

        let mut r = PickleReader::with_header(&content).unwrap();
        assert!(matches!(r.read_string(), Err(SnssError::BadLength(-5))));
    }

    #[test]
    fn raw_struct_payload_has_no_header() {
        let mut body = Vec::new();
        body.extend_from_slice(&7i32.to_le_bytes());
        body.extend_from_slice(&9i32.to_le_bytes());

        let mut r = PickleReader::without_header(&body);
        assert_eq!(r.read_i32().unwrap(), 7);
        assert_eq!(r.read_i32().unwrap(), 9);
        assert!(r.is_empty());
    }

    #[test]
    fn header_shorter_than_four_bytes_is_rejected() {
        assert!(matches!(
            PickleReader::with_header(&[1, 2]),
            Err(SnssError::Truncated { .. })
        ));
    }
}
