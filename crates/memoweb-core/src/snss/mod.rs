//! Decoding of Chromium session files, known as SNSS.
//!
//! Chrome does not offer an interface for listing open tabs. The remote
//! debugging protocol would, but only when the browser was started with
//! `--remote-debugging-port`, which cannot be assumed for an already running
//! browser. The session files Chrome keeps for crash recovery are therefore
//! the only source that works on a live browser without reconfiguring it.
//!
//! The files live in the profile directory under `Sessions/`, named
//! `Session_<timestamp>`. They are read only: this crate never writes them,
//! because a concurrent write would corrupt the running browser's state.
//!
//! Layering, from bytes to model:
//!
//! 1. [`record`] splits the file into commands.
//! 2. [`pickle`] decodes the payload of a single command.
//! 3. [`commands`] names the command identifiers.
//! 4. [`session`] replays the log into windows and tabs.
//!
//! [`builder`] writes the same format, for tests only.

pub mod builder;
pub mod commands;
pub mod pickle;
pub mod record;
pub mod session;

pub use record::{Record, RecordReader};
pub use session::{Navigation, RawSession, RawTab, RawWindow};

/// Why a session file could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SnssError {
    /// The file does not start with `SNSS`.
    #[error("not a Chromium session file: expected magic \"SNSS\", found {0:?}")]
    BadMagic([u8; 4]),

    /// A field ran past the end of the available bytes.
    #[error("truncated payload: needed {needed} bytes, {available} available")]
    Truncated {
        /// Bytes the field required.
        needed: usize,
        /// Bytes actually left.
        available: usize,
    },

    /// A length field held a value that cannot be a length.
    #[error("invalid length field: {0}")]
    BadLength(i64),
}
