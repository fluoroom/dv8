//! Error type shared by the engine and its frontends.

use std::fmt;

/// Errors produced by dv8 engine operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DvError {
    /// A caller-supplied buffer was too small for the requested operation.
    BufferTooSmall,
    /// The configuration is invalid (with a human readable reason).
    InvalidConfig(&'static str),
    /// The requested feature or mode is not implemented by this build.
    Unsupported(&'static str),
    /// A payload did not fit the frame format of the selected mode.
    PayloadTooLarge,
    /// A payload did not have the expected size for the selected mode.
    BadPayloadSize,
    /// A frame could not be encoded (with a reason).
    Encode(&'static str),
    /// A frame could not be decoded (with a reason).
    Decode(&'static str),
    /// The transmitter was not keyed when audio was requested.
    NotKeyed,
    /// An operating system or browser resource failed.
    Platform(&'static str),
}

impl fmt::Display for DvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferTooSmall => f.write_str("buffer too small"),
            Self::InvalidConfig(s) => write!(f, "invalid configuration: {s}"),
            Self::Unsupported(s) => write!(f, "unsupported: {s}"),
            Self::PayloadTooLarge => f.write_str("payload too large for frame"),
            Self::BadPayloadSize => f.write_str("payload has the wrong size"),
            Self::Encode(s) => write!(f, "encode error: {s}"),
            Self::Decode(s) => write!(f, "decode error: {s}"),
            Self::NotKeyed => f.write_str("transmitter is not keyed"),
            Self::Platform(s) => write!(f, "platform error: {s}"),
        }
    }
}

impl std::error::Error for DvError {}

/// Convenience result alias.
pub type Result<T> = std::result::Result<T, DvError>;
