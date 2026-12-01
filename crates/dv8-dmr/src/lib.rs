//! # dv8-dmr
//!
//! DMR Tier II (ETSI TS 102 361) voice mode for the dv8 engine.
//!
//! The mode is implemented at the RF/link layer: 4FSK modem, 30 ms slots,
//! BPTC(196,96) and RS(12,9) protected call control, and opaque 72-bit AMBE+2
//! vocoder frames. dv8 never encodes or decodes AMBE; the frontend supplies or
//! consumes 9-byte codewords (silence frames are built in).
//!
//! Supported:
//! * voice bursts (three 72-bit codewords each) in both directions;
//! * Voice LC header and Terminator (group or unit-to-unit) so receivers show
//!   colour code, talkgroup and source ID;
//! * MSIBS data sync detection, polarity resolution and slot timing;
//! * raw AMBE import/export and the canonical silence frame.
//!
//! Not implemented yet: CACH Short LC, embedded LC fragments, CSBK/UDT and
//! CACH-based slot discovery. The transmitter sends subscriber (MS) bursts,
//! which is what a radio does on a simplex link or into a repeater.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod bptc;
pub mod burst;
pub mod consts;
pub mod golay;
pub mod lc;
pub mod rs;
pub mod rx;
pub mod tx;

pub use burst::{data_burst, decode_data, decode_voice, voice_burst};
pub use lc::Lc;
pub use rx::DmrReceiver;
pub use tx::{DmrConfig, DmrTransmitter};

/// Convert packed bytes to a 0/1 bit vector, MSB-first.
pub fn bytes_to_bits(data: &[u8]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(data.len() * 8);
    for i in 0..data.len() * 8 {
        bits.push(dv8_core::bits::get(data, i) as u8);
    }
    bits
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

/// Bits of an unsigned value, MSB-first, `n` bits.
pub fn u64_bits(value: u64, n: usize) -> Vec<u8> {
    (0..n).map(|i| ((value >> (n - 1 - i)) & 1) as u8).collect()
}

/// Read `n` bits from a 0/1 slice.
pub fn bits_u32(bits: &[u8], start: usize, n: usize) -> u32 {
    let mut v = 0u32;
    for i in 0..n {
        v = (v << 1) | (bits.get(start + i).copied().unwrap_or(0) & 1) as u32;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_packing() {
        let data = [0xA5u8, 0x3C];
        assert_eq!(bits_to_bytes(&bytes_to_bits(&data)), data);
        assert_eq!(bytes_to_bits(&[0x80]), vec![1, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn value_bits() {
        assert_eq!(u64_bits(0b1011, 4), vec![1, 0, 1, 1]);
        let bits = u64_bits(0x1234, 16);
        assert_eq!(bits_u32(&bits, 0, 16), 0x1234);
    }
}
