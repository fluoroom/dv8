//! # dv8-ysf
//!
//! Yaesu System Fusion (C4FM) mode for the dv8 engine.
//!
//! Implements the 9600 bps C4FM link: 100 ms frames, the 40-bit sync word, the
//! 25-byte FICH (Golay + K=5 convolutional code + interleaving + CCITT CRC),
//! the 45-byte CSD callsign channel, and V/D Mode 1 voice (five 72-bit AMBE+2
//! codewords per frame).
//!
//! AMBE is opaque here, as in every dv8 mode. The transmitter sends the
//! canonical AMBE+2 silence frame, imported 72-bit frames, or nothing
//! intelligible; it never encodes speech.
//!
//! Scope: V/D Mode 1 (the normal voice mode), high deviation, group calls.
//! Text/GPS/DG-ID filtering, V/D Mode 2, data-FR/voice-FR and WIRES-X framing
//! are not implemented (see `PROJECT_STATE.md`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod consts;
pub mod conv;
pub mod crc;
pub mod csd;
pub mod fich;
pub mod frame;
pub mod golay;
pub mod rx;
pub mod tx;

pub use csd::Csd;
pub use fich::Fich;
pub use rx::YsfReceiver;
pub use tx::{YsfConfig, YsfTransmitter};

/// Convert packed bytes to on-air bits, MSB-first (the C4FM convention).
pub fn bytes_to_bits(data: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(data.len() * 8);
    for i in 0..data.len() * 8 {
        bits.push(dv8_core::bits::get(data, i) as u8);
    }
    bits
}

/// Pack on-air bits (MSB-first) into bytes.
pub fn bits_to_bytes(bits: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; (bits.len() + 7) / 8];
    for (i, &b) in bits.iter().enumerate() {
        if b & 1 != 0 {
            dv8_core::bits::set(&mut out, i, true);
        }
    }
    out
}

/// Read `n` bits from a 0/1 slice.
pub fn bits_u32(bits: &[u8], start: usize, n: usize) -> u32 {
    let mut v = 0u32;
    for i in 0..n {
        v = (v << 1) | (bits.get(start + i).copied().unwrap_or(0) & 1) as u32;
    }
    v
}

/// Write the low `n` bits of `value` into a 0/1 slice, MSB-first.
pub fn bits_set_u32(bits: &mut [u8], start: usize, n: usize, value: u32) {
    for i in 0..n {
        if start + i < bits.len() {
            bits[start + i] = ((value >> (n - 1 - i)) & 1) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_roundtrip() {
        let data = [0xD4u8, 0x71, 0x00, 0xFF];
        assert_eq!(bits_to_bytes(&bytes_to_bits(&data)), data);
        assert_eq!(&bytes_to_bits(&[0x80])[..4], &[1, 0, 0, 0]);
    }
}
