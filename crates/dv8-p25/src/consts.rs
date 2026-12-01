//! P25 Phase 1 constants.

/// 48-bit frame sync, as transmitted MSB-first.
pub const SYNC_BYTES: [u8; 6] = [0x55, 0x75, 0xF5, 0xFF, 0x77, 0xFF];

/// P25 preamble/idle byte written before a transmission (200 ms).
pub const PREAMBLE_BYTE: u8 = 0x77;
pub const PREAMBLE_BYTES: usize = 240;

/// LDU length in bytes/bits; includes sync and NID.
pub const LDU_BYTES: usize = 216;
pub const LDU_BITS: usize = LDU_BYTES * 8;

/// TDU length in bytes (sync + NID + idle).
pub const TDU_BYTES: usize = 18;

/// NID length.
pub const NID_BYTES: usize = 8;

/// IMBE wire frame length: 144 bits, FEC included.
pub const VOICE_BYTES: usize = 18;
pub const VOICE_FRAMES: usize = 9;

/// NID DUID values.
pub const DUID_HEADER: u8 = 0x00;
pub const DUID_TERM: u8 = 0x03;
pub const DUID_LDU1: u8 = 0x05;
pub const DUID_TSDU: u8 = 0x07;
pub const DUID_LDU2: u8 = 0x0A;
pub const DUID_PDU: u8 = 0x0C;
pub const DUID_TERM_LC: u8 = 0x0F;

/// Status-symbol positions start and repeat.
pub const SS0_START: usize = 70;
pub const SS1_START: usize = 71;
pub const SS_INCREMENT: usize = 72;

/// Voice-field bit ranges inside the LDU (status symbols included).
pub const VOICE_RANGES: [(usize, usize); VOICE_FRAMES] = [
    (114, 262),
    (262, 410),
    (452, 600),
    (640, 788),
    (830, 978),
    (1020, 1168),
    (1208, 1356),
    (1398, 1546),
    (1578, 1726),
];

/// Link-control field bit ranges inside the LDU (status symbols included).
pub const LC_RANGES: [(usize, usize); 6] = [
    (410, 452),
    (600, 640),
    (788, 830),
    (978, 1020),
    (1168, 1208),
    (1356, 1398),
];

/// Link-control format values.
pub const LCF_GROUP: u8 = 0x00;
pub const LCF_PRIVATE: u8 = 0x03;

/// Unencrypted algorithm ID for LDU2.
pub const ALGO_UNENCRYPT: u8 = 0x80;

/// Transmitter configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct P25Config {
    /// 12-bit network access code.
    pub nac: u16,
    /// 24-bit source subscriber ID.
    pub src: u32,
    /// Destination: 16-bit talkgroup for group calls, 24-bit unit for private.
    pub dst: u32,
    /// Group call (true) or unit-to-unit (false).
    pub group: bool,
}

impl Default for P25Config {
    fn default() -> Self {
        Self {
            nac: 0x293,
            src: 1,
            dst: 1,
            group: true,
        }
    }
}

/// Symbol levels for dibits 00, 01, 10, 11 (same mapping as YSF/P25).
pub const DIBIT_TO_LEVEL: [f32; 4] = [-1.0, -3.0, 1.0, 3.0];

/// Convert packed bits (MSB-first) to P25 symbol levels.
pub fn bits_to_symbols(bits: &[u8]) -> Vec<f32> {
    bits.chunks(2)
        .map(|c| {
            let d = ((c[0] & 1) << 1) | c.get(1).copied().unwrap_or(0) & 1;
            DIBIT_TO_LEVEL[d as usize]
        })
        .collect()
}

/// Convert bytes to bytes of bits (MSB-first), as used by the LDU helpers.
pub fn bytes_to_bits(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 8);
    for &b in data {
        for i in (0..8).rev() {
            out.push((b >> i) & 1);
        }
    }
    out
}

/// Convert a bit vector to packed bytes.
pub fn bits_to_bytes(bits: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; bits.len().div_ceil(8)];
    for (i, &b) in bits.iter().enumerate() {
        if b & 1 != 0 {
            out[i >> 3] |= 0x80 >> (i & 7);
        }
    }
    out
}

/// A valid on-air silence IMBE frame (18 bytes, FEC included), produced by
/// the P25 IMBE encoder for 160 zero samples. Used when the transmit queue
/// starves between voice frames.
pub const SILENCE_IMBE: [u8; VOICE_BYTES] = [
    0x14, 0x33, 0xF9, 0xC8, 0x02, 0xCC, 0x7C, 0x3B, 0x51, 0x4B, 0x00, 0xB6, 0xAA, 0xE9, 0xBF, 0xA2,
    0x89, 0xED,
];
