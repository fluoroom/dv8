//! Frontend-facing traits.
//!
//! A frontend (browser page, CLI, SDR host) only needs to implement the small
//! audio/PTT traits here and drive the mode receivers/transmitters. Nothing in
//! this module knows about any particular mode.

use std::fmt;

use crate::error::DvError;
use crate::event::{RxEvent, RxStatus, TxPayload, TxStatus};

/// Error from an audio backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioError {
    /// The device disappeared or was never opened.
    Closed,
    /// The backend could not keep up.
    Overrun,
    /// The backend is not configured.
    NotConfigured,
    /// Generic platform error.
    Other,
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => f.write_str("audio device closed"),
            Self::Overrun => f.write_str("audio overrun"),
            Self::NotConfigured => f.write_str("audio not configured"),
            Self::Other => f.write_str("audio error"),
        }
    }
}

impl std::error::Error for AudioError {}

/// Error from a PTT backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PttError {
    /// The serial port is not open.
    NotOpen,
    /// The port does not expose the requested modem control line.
    UnsupportedLine,
    /// Generic platform error.
    Io,
}

impl fmt::Display for PttError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOpen => f.write_str("PTT port not open"),
            Self::UnsupportedLine => f.write_str("PTT line unsupported"),
            Self::Io => f.write_str("PTT I/O error"),
        }
    }
}

impl std::error::Error for PttError {}

/// Blocking 48 kHz mono audio source (radio discriminator output).
pub trait AudioSource {
    /// Read up to `out.len()` samples. Returns the number written.
    fn read(&mut self, out: &mut [f32]) -> Result<usize, AudioError>;
}

/// Blocking 48 kHz mono audio sink (radio modulator input).
pub trait AudioSink {
    /// Write all samples, blocking until queued.
    fn write(&mut self, samples: &[f32]) -> Result<(), AudioError>;
}

/// Push-to-talk control line.
///
/// The reference implementation used by both the web page and the CLI keys the
/// radio through DTR or RTS of a USB serial adapter (or the radio's CAT/CI-V
/// interface); implementations are free to do whatever the hardware needs.
pub trait Ptt {
    /// Key (`true`) or unkey (`false`) the transmitter.
    fn set(&mut self, keyed: bool) -> Result<(), PttError>;
    /// Last requested state.
    fn keyed(&self) -> bool;
}

/// A digital voice receiver.
///
/// `process` is called with arbitrary sized 48 kHz blocks. It must be fast and
/// must not block; frontends call it from their audio thread or a worker.
pub trait Receiver {
    /// Feed discriminator audio and collect decoded events.
    fn process(&mut self, input: &[f32], events: &mut Vec<RxEvent>);
    /// Poll continuous status.
    fn status(&self) -> RxStatus;
    /// Drop all state (sync, AGC, counters) for a mode or channel change.
    fn reset(&mut self);
}

/// A digital voice transmitter.
///
/// The frontend keys the radio, pushes coded payloads, then repeatedly pulls
/// 48 kHz audio. `pull` must always fill the buffer while keyed, emitting idle
/// frames or silence as the mode requires.
pub trait Transmitter {
    /// Key/unkey. Keying starts the mode's over (preamble, header, ...).
    fn key(&mut self, on: bool);
    /// Queue a payload. May return [`DvError::Unsupported`] for payloads the
    /// mode does not carry.
    fn push(&mut self, payload: TxPayload) -> Result<(), DvError>;
    /// Fill `out` with modulator audio. Returns the number of samples written.
    fn pull(&mut self, out: &mut [f32]) -> usize;
    /// True when nothing is queued and no burst is in flight.
    fn is_idle(&self) -> bool;
    /// Poll status.
    fn status(&self) -> TxStatus;
    /// Drop all state.
    fn reset(&mut self);
}
