//! # dv8-core
//!
//! Mode-agnostic foundation for the **dv8** digital voice engine.
//!
//! `dv8-core` contains everything that is not specific to one digital voice
//! mode: the audio/PTT frontend traits, the event vocabulary shared by all
//! modes, and the DSP/FEC building blocks used by the mode crates
//! ([`dv8_m17`], [`dv8_dmr`], [`dv8_dstar`]).
//!
//! The engine is designed around a **push/pull** model so it can be driven by
//! any frontend (browser, CLI, SDR host, embedded board) without callbacks:
//!
//! * a receiver implements [`traits::Receiver`] and is fed 48 kHz `f32`
//!   discriminator audio in arbitrary sized chunks, emitting [`event::RxEvent`]s;
//! * a transmitter implements [`traits::Transmitter`], accepts framed payloads
//!   and is pulled for 48 kHz `f32` audio to feed the radio's modulator input.
//!
//! Both directions are allocation-light: buffers are reused and the only heap
//! traffic in the steady state is the caller's event vector.
//!
//! ## Signal model
//!
//! dv8 is **not** an SDR engine. The input is the already FM-demodulated
//! discriminator output of a radio's 9600 baud data port, i.e. the
//! instantaneous frequency deviation of the carrier as an audio waveform.
//! The output is the inverse: a waveform fed to the radio's direct modulator
//! input, where amplitude is proportional to carrier deviation.
//!
//! All processing is therefore real-valued baseband: no carrier recovery and
//! no IQ stream is required. Symbol timing is recovered with a Gardner loop
//! operating at two samples per symbol.
//!
//! ## Feature-agnostic by construction
//!
//! Mode crates never import each other and never depend on a vocoder. Voice
//! payloads are opaque bit vectors ([`event::VoiceFrame`]); codecs live in
//! frontends or in the optional `dv8-vocoder` crate. This keeps the engine
//! usable by anyone, including frontends that plug in a hardware AMBE codec.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![warn(rust_2018_idioms)]

pub mod bits;
pub mod dsp;
pub mod error;
pub mod event;
pub mod fec;
pub mod math;
pub mod traits;

pub use error::DvError;
pub use event::{
    Callsign, Codec, DvMode, HeaderInfo, HeaderKind, RxEvent, RxStatus, SyncInfo, Text, TxPayload,
    TxStatus, VoiceFrame,
};
pub use traits::{AudioSink, AudioSource, Ptt, Receiver, Transmitter};

/// Native sample rate of every dv8 frontend. Radios expose their discriminator
/// audio as an audio stream; 48 kHz is what browsers, USB sound cards and the
/// common SBCs give use without resampling surprises.
pub const SAMPLE_RATE: u32 = 48_000;

/// Duration of the canonical audio block, in milliseconds.
pub const BLOCK_MS: usize = 10;

/// Samples in one [`BLOCK_MS`] millisecond block at [`SAMPLE_RATE`].
pub const BLOCK_SAMPLES: usize = SAMPLE_RATE as usize / 1000 * BLOCK_MS;

/// Maximum number of bits carried by one voice frame event (16 bytes).
pub const MAX_VOICE_BITS: usize = 128;

/// Convert a linear amplitude ratio to dBFS-style decibels.
pub fn amp_to_db(amp: f32) -> f32 {
    20.0 * (amp.abs() + 1e-9).log10()
}

/// Clamp a value into `[lo, hi]`.
pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_constants_are_consistent() {
        assert_eq!(BLOCK_SAMPLES, (SAMPLE_RATE as usize * BLOCK_MS) / 1000);
    }

    #[test]
    fn db_conversion() {
        assert!((amp_to_db(1.0) - 0.0).abs() < 1e-4);
        assert!((amp_to_db(0.5) + 6.0206).abs() < 1e-2);
    }
}
