//! Writers for Chromium pickles and session files.
//!
//! These exist so tests can build session files byte for byte instead of
//! depending on a real Chrome profile, which would make them machine
//! dependent. They are public because the integration tests under `tests/`
//! need them too, and because they document the format by construction.
//!
//! They are not used to drive a browser: this crate never writes to a real
//! session file. See `CLAUDE.md` for why that would be unsafe.

/// Builds a `base::Pickle` payload, header included.
#[derive(Debug, Default, Clone)]
pub struct PickleWriter {
    body: Vec<u8>,
}

impl PickleWriter {
    /// An empty pickle.
    pub fn new() -> Self {
        return Self::default();
    }

    /// Append a 32-bit integer.
    pub fn i32(&mut self, value: i32) -> &mut Self {
        self.body.extend_from_slice(&value.to_le_bytes());
        return self;
    }

    /// Append a boolean, stored as a 32-bit integer.
    pub fn bool(&mut self, value: bool) -> &mut Self {
        return self.i32(i32::from(value));
    }

    /// Append a UTF-8 string: byte count, bytes, padding to four bytes.
    pub fn string(&mut self, value: &str) -> &mut Self {
        self.i32(value.len() as i32);
        self.body.extend_from_slice(value.as_bytes());
        self.pad();
        return self;
    }

    /// Append a UTF-16 string: character count, code units, padding.
    pub fn string16(&mut self, value: &str) -> &mut Self {
        let units: Vec<u16> = value.encode_utf16().collect();
        self.i32(units.len() as i32);
        for unit in units {
            self.body.extend_from_slice(&unit.to_le_bytes());
        }
        self.pad();
        return self;
    }

    fn pad(&mut self) {
        while !self.body.len().is_multiple_of(4) {
            self.body.push(0);
        }
    }

    /// The payload with the `uint32` length header Chromium prepends.
    pub fn finish(&self) -> Vec<u8> {
        let mut out = (self.body.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(&self.body);
        return out;
    }
}

/// Builds a session file: the `SNSS` header followed by framed commands.
#[derive(Debug, Clone)]
pub struct SessionFileBuilder {
    bytes: Vec<u8>,
}

impl SessionFileBuilder {
    /// Start a file declaring the given format version.
    pub fn new(version: i32) -> Self {
        let mut bytes = super::record::MAGIC.to_vec();
        bytes.extend_from_slice(&version.to_le_bytes());
        return Self { bytes };
    }

    /// Append a command with an already-encoded payload.
    ///
    /// Payloads longer than what the `uint16` size field can hold are
    /// truncated, exactly as Chromium does.
    pub fn raw_command(&mut self, id: u8, content: &[u8]) -> &mut Self {
        let max_content = usize::from(u16::MAX) - 1;
        let content = &content[..content.len().min(max_content)];
        let size = (content.len() + 1) as u16;
        self.bytes.extend_from_slice(&size.to_le_bytes());
        self.bytes.push(id);
        self.bytes.extend_from_slice(content);
        return self;
    }

    /// Append a command whose payload is a pickle.
    pub fn pickle_command(&mut self, id: u8, pickle: &PickleWriter) -> &mut Self {
        return self.raw_command(id, &pickle.finish());
    }

    /// Append a command whose payload is a raw sequence of 32-bit integers,
    /// the shape Chromium uses for its small fixed-size commands.
    pub fn struct_command(&mut self, id: u8, fields: &[i32]) -> &mut Self {
        let mut content = Vec::with_capacity(fields.len() * 4);
        for field in fields {
            content.extend_from_slice(&field.to_le_bytes());
        }
        return self.raw_command(id, &content);
    }

    /// The complete file contents.
    pub fn finish(&self) -> Vec<u8> {
        return self.bytes.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickle_header_states_the_payload_length() {
        let mut w = PickleWriter::new();
        w.i32(1).i32(2);
        let bytes = w.finish();
        assert_eq!(&bytes[..4], &8u32.to_le_bytes());
        assert_eq!(bytes.len(), 12);
    }

    #[test]
    fn strings_are_padded_to_four_bytes() {
        let mut w = PickleWriter::new();
        w.string("ab");
        // 4 bytes of length, 2 of content, 2 of padding.
        assert_eq!(w.finish().len(), 4 + 8);
    }

    #[test]
    fn session_file_starts_with_the_magic_and_version() {
        let bytes = SessionFileBuilder::new(3).finish();
        assert_eq!(&bytes[..4], b"SNSS");
        assert_eq!(&bytes[4..8], &3i32.to_le_bytes());
    }
}
