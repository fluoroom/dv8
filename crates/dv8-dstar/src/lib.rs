//! # dv8-dstar
//!
//! D-STAR DV mode for the dv8 engine.
//!
//! Implements the 4800 bit/s GMSK link layer: 20 ms voice frames (72 bits of
//! AMBE plus 24 bits of slow data), the 41-byte header with CRC-16/X-25 and a
//! K=3 convolutional code, the 24x28 interleaver, the 127-bit header PN, the
//! slow-data scrambler, data sync and end-of-transmission patterns.
//!
//! AMBE is treated as an opaque 9-byte codeword. A transmitter without a
//! vocoder sends the canonical null frame, imported frames, or (as the UI
//! makes explicit) nothing intelligible. Receivers emit the 72-bit frames for
//! an external decoder.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod consts;
pub mod conv;
pub mod crc;
pub mod frame;
pub mod header;
pub mod pn;
pub mod rx;
pub mod tx;

pub use header::Header;
pub use rx::DStarReceiver;
pub use tx::{DStarConfig, DStarTransmitter};

/// Samples per symbol at the 48 kHz engine rate.
pub const SPS: usize = 10;
/// Bits (symbols) in one 20 ms voice frame.
pub const FRAME_BITS: usize = 96;
/// Samples in one 20 ms frame.
pub const FRAME_SAMPLES: usize = 960;
/// Frames in a slow-data superframe.
pub const SUPERFRAME: usize = 21;

/// Convert packed bytes to on-air bits, LSB-first within each byte.
pub fn bytes_to_bits(data: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(data.len() * 8);
    for &b in data {
        for i in 0..8 {
            bits.push((b >> i) & 1);
        }
    }
    bits
}

/// Pack on-air bits (LSB-first) into bytes.
pub fn bits_to_bytes(bits: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; (bits.len() + 7) / 8];
    for (i, &b) in bits.iter().enumerate() {
        if b & 1 != 0 {
            out[i / 8] |= 1 << (i % 8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsb_packing_roundtrip() {
        let data = [0x55u8, 0xC8, 0x7A];
        assert_eq!(bits_to_bytes(&bytes_to_bits(&data)), data);
        assert_eq!(&bytes_to_bits(&[0x01])[..4], &[1, 0, 0, 0]);
    }
}
