//! # dv8-m17
//!
//! M17 (spec 2.1.1) digital voice mode for the dv8 engine.
//!
//! M17 is the only mode in dv8 with an open, fully specified vocoder: Codec2
//! 3200. The mode crate itself stays codec agnostic — it carries 16-byte
//! stream payloads (two Codec2 3200 frames, 40 ms) and lets the frontend run
//! the vocoder.
//!
//! Implements:
//! * 4FSK at 4800 sym/s with RRC α=0.5, deviations ±2.4 kHz / ±0.8 kHz;
//! * 40 ms frames: 16-bit sync + 368 payload bits;
//! * LSF (240 bits) with CRC-16/M17, callsign base-40 encoding;
//! * convolutional FEC K=5 rate 1/2, P1/P2/P3 puncturing, QPP interleaving
//!   and the fixed 368-bit randomizer;
//! * Golay(24,12) LICH protection and the 6-frame LSF superframe;
//! * preamble and end-of-transmission symbol sequences;
//! * a streaming [`M17Receiver`] and [`M17Transmitter`].
//!
//! No code is copied from libm17 or the C++ demodulator; the implementation
//! follows the published air interface and is checked against generated
//! vectors in the test suite.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod callsign;
pub mod consts;
pub mod conv;
pub mod frame;
pub mod golay;
pub mod interleave;
pub mod lsf;
pub mod puncture;
pub mod randomizer;
pub mod rx;
pub mod tx;

pub use frame::{DecodedFrame, FrameKind};
pub use lsf::Lsf;
pub use rx::M17Receiver;
pub use tx::{M17Config, M17Transmitter};

pub use consts::{FRAME_BITS, FRAME_SAMPLES, FRAME_SYMBOLS, PAYLOAD_SYMBOLS, SPS};

/// Convert packed bytes to a 0/1 bit vector, MSB-first.
pub fn bytes_to_bits(data: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(data.len() * 8);
    for i in 0..data.len() * 8 {
        bits.push(dv8_core::bits::get(data, i) as u8);
    }
    bits
}

/// Read `n` bits (n <= 32) from a 0/1 bit slice, MSB-first.
pub fn bits_u32(bits: &[u8], start: usize, n: usize) -> u32 {
    let mut v = 0u32;
    for i in 0..n {
        v = (v << 1) | (bits.get(start + i).copied().unwrap_or(0) & 1) as u32;
    }
    v
}

/// Write the low `n` bits of `value` into a 0/1 bit slice, MSB-first.
pub fn bits_set_u32(bits: &mut [u8], start: usize, n: usize, value: u32) {
    for i in 0..n {
        if start + i < bits.len() {
            bits[start + i] = ((value >> (n - 1 - i)) & 1) as u8;
        }
    }
}

/// Pack a 0/1 bit vector into bytes, MSB-first.
pub fn bits_to_bytes(bits: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; (bits.len() + 7) / 8];
    for (i, &b) in bits.iter().enumerate() {
        if b & 1 != 0 {
            dv8_core::bits::set(&mut out, i, true);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_packing_roundtrip() {
        let data = [0xA5u8, 0x3C, 0xFF, 0x00];
        let bits = bytes_to_bits(&data);
        assert_eq!(bits.len(), 32);
        assert_eq!(bits_to_bytes(&bits), data);
    }
}
