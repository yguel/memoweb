//! Framing of a Chromium session file (SNSS).
//!
//! A session file is an append-only command log, not a snapshot. Its layout is:
//!
//! ```text
//! "SNSS"            4 bytes, magic
//! version           int32, little endian (1 or 3 in practice)
//! repeated records:
//!   size            uint16, size of (id + content)
//!   id              uint8, the command identifier
//!   content         size - 1 bytes
//! ```
//!
//! Because the log is replayed rather than read, a later command overrides an
//! earlier one and a close command cancels what came before it. The reader
//! therefore yields records in file order and leaves interpretation to
//! [`super::session`].

use super::SnssError;

/// Magic bytes at the start of every session file.
pub const MAGIC: &[u8; 4] = b"SNSS";

/// Header length: magic plus version.
const HEADER_LEN: usize = 8;

/// One command from the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record<'a> {
    /// Command identifier, see [`super::commands`].
    pub id: u8,
    /// Command payload, excluding the identifier byte.
    pub content: &'a [u8],
}

/// Iterator over the commands of a session file.
#[derive(Debug, Clone)]
pub struct RecordReader<'a> {
    data: &'a [u8],
    offset: usize,
    version: i32,
}

impl<'a> RecordReader<'a> {
    /// Validate the header and position the cursor on the first record.
    pub fn new(data: &'a [u8]) -> Result<Self, SnssError> {
        if data.len() < HEADER_LEN {
            return Err(SnssError::Truncated {
                needed: HEADER_LEN,
                available: data.len(),
            });
        }
        if &data[..4] != MAGIC {
            let mut found = [0u8; 4];
            found.copy_from_slice(&data[..4]);
            return Err(SnssError::BadMagic(found));
        }
        let version = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        return Ok(Self {
            data,
            offset: HEADER_LEN,
            version,
        });
    }

    /// Format version declared by the file.
    pub fn version(&self) -> i32 {
        return self.version;
    }
}

impl<'a> Iterator for RecordReader<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Record<'a>> {
        // A record needs at least its size field and one identifier byte.
        if self.offset + 2 > self.data.len() {
            return None;
        }
        let size =
            u16::from_le_bytes([self.data[self.offset], self.data[self.offset + 1]]) as usize;
        self.offset += 2;

        // A zero size marks the end of the useful part of the file, and a size
        // that runs past the end means the file was truncated mid-write. Both
        // are normal for a session Chromium is still writing to, so stop
        // quietly instead of reporting an error.
        if size == 0 || self.offset + size > self.data.len() {
            self.offset = self.data.len();
            return None;
        }

        let id = self.data[self.offset];
        let content = &self.data[self.offset + 1..self.offset + size];
        self.offset += size;
        return Some(Record { id, content });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snss::builder::SessionFileBuilder;

    #[test]
    fn reads_header_and_records_in_order() {
        let mut b = SessionFileBuilder::new(3);
        b.raw_command(7, &[1, 2, 3]);
        b.raw_command(9, &[4]);
        let bytes = b.finish();

        let reader = RecordReader::new(&bytes).unwrap();
        assert_eq!(reader.version(), 3);
        let records: Vec<_> = reader.collect();
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[0],
            Record {
                id: 7,
                content: &[1, 2, 3]
            }
        );
        assert_eq!(
            records[1],
            Record {
                id: 9,
                content: &[4]
            }
        );
    }

    #[test]
    fn wrong_magic_is_rejected() {
        let bytes = b"XXXX\x03\0\0\0".to_vec();
        assert!(matches!(
            RecordReader::new(&bytes),
            Err(SnssError::BadMagic(_))
        ));
    }

    #[test]
    fn short_file_is_rejected() {
        assert!(matches!(
            RecordReader::new(b"SN"),
            Err(SnssError::Truncated { .. })
        ));
    }

    #[test]
    fn truncated_trailing_record_stops_iteration_quietly() {
        let mut b = SessionFileBuilder::new(3);
        b.raw_command(7, &[1, 2, 3]);
        let mut bytes = b.finish();
        // Announce a 40-byte record but supply only two bytes.
        bytes.extend_from_slice(&40u16.to_le_bytes());
        bytes.extend_from_slice(&[5, 6]);

        let records: Vec<_> = RecordReader::new(&bytes).unwrap().collect();
        assert_eq!(records.len(), 1, "the complete record is still returned");
    }

    #[test]
    fn empty_log_yields_no_records() {
        let bytes = SessionFileBuilder::new(1).finish();
        assert_eq!(RecordReader::new(&bytes).unwrap().count(), 0);
    }
}
