//! D-STAR 41-byte header and its 660-bit protected burst.

use dv8_core::Callsign;

use crate::consts::*;
use crate::{bits_to_bytes, bytes_to_bits, conv, crc, pn};

/// A D-STAR DV header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Flag byte 1.
    pub flag1: u8,
    /// Flag byte 2.
    pub flag2: u8,
    /// Flag byte 3.
    pub flag3: u8,
    /// Destination repeater (8 chars).
    pub rptr2: [u8; 8],
    /// Access repeater (8 chars).
    pub rptr1: [u8; 8],
    /// Destination callsign (8 chars).
    pub urcall: [u8; 8],
    /// Originating callsign (8 chars).
    pub mycall1: [u8; 8],
    /// Four-character suffix.
    pub mycall2: [u8; 4],
}

impl Default for Header {
    fn default() -> Self {
        Self {
            flag1: 0,
            flag2: 0,
            flag3: 0,
            rptr2: field8("DIRECT"),
            rptr1: field8("DIRECT"),
            urcall: field8("CQCQCQ"),
            mycall1: field8("N0CALL"),
            mycall2: field4(""),
        }
    }
}

fn field8(s: &str) -> [u8; 8] {
    let mut out = [b' '; 8];
    let n = s.len().min(8);
    out[..n].copy_from_slice(&s.as_bytes()[..n]);
    out
}

fn field4(s: &str) -> [u8; 4] {
    let mut out = [b' '; 4];
    let n = s.len().min(4);
    out[..n].copy_from_slice(&s.as_bytes()[..n]);
    out
}

fn trim(bytes: &[u8]) -> Callsign {
    let end = bytes
        .iter()
        .rposition(|&b| b != b' ' && b != 0)
        .map(|i| i + 1)
        .unwrap_or(0);
    Callsign::from_bytes(&bytes[..end])
}

impl Header {
    /// Build from callsign-like strings.
    pub fn new(rptr2: &str, rptr1: &str, urcall: &str, mycall: &str, suffix: &str) -> Self {
        Self {
            flag1: 0,
            flag2: 0,
            flag3: 0,
            rptr2: field8(rptr2),
            rptr1: field8(rptr1),
            urcall: field8(urcall),
            mycall1: field8(mycall),
            mycall2: field4(suffix),
        }
    }

    /// Destination repeater field.
    pub fn rptr2_call(&self) -> Callsign {
        trim(&self.rptr2)
    }

    /// Access repeater field.
    pub fn rptr1_call(&self) -> Callsign {
        trim(&self.rptr1)
    }

    /// Destination callsign.
    pub fn urcall_call(&self) -> Callsign {
        trim(&self.urcall)
    }

    /// Source callsign with suffix appended when present.
    pub fn source_call(&self) -> Callsign {
        let mut buf = [0u8; 12];
        let mut n = 0;
        for &b in self.mycall1.iter() {
            if b == b' ' {
                break;
            }
            buf[n] = b;
            n += 1;
        }
        let suffix = trim(&self.mycall2);
        if !suffix.is_empty() {
            for &b in suffix.as_bytes() {
                if n < buf.len() {
                    buf[n] = b;
                    n += 1;
                }
            }
        }
        Callsign::from_bytes(&buf[..n])
    }

    /// Pack the 41 header bytes with the CRC appended.
    pub fn to_bytes(&self) -> [u8; HEADER_BYTES] {
        let mut out = [0u8; HEADER_BYTES];
        out[0] = self.flag1;
        out[1] = self.flag2;
        out[2] = self.flag3;
        out[3..11].copy_from_slice(&self.rptr2);
        out[11..19].copy_from_slice(&self.rptr1);
        out[19..27].copy_from_slice(&self.urcall);
        out[27..35].copy_from_slice(&self.mycall1);
        out[35..39].copy_from_slice(&self.mycall2);
        let crc = crc::x25(&out[..39]);
        out[39..41].copy_from_slice(&crc.to_le_bytes());
        out
    }

    /// Parse and verify 41 header bytes.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER_BYTES || !crc::check(&bytes[..HEADER_BYTES]) {
            return None;
        }
        Some(Self {
            flag1: bytes[0],
            flag2: bytes[1],
            flag3: bytes[2],
            rptr2: bytes[3..11].try_into().ok()?,
            rptr1: bytes[11..19].try_into().ok()?,
            urcall: bytes[19..27].try_into().ok()?,
            mycall1: bytes[27..35].try_into().ok()?,
            mycall2: bytes[35..39].try_into().ok()?,
        })
    }

    /// Encode the 83-byte protected block (4-bit lead + 660 coded bits).
    pub fn encode_block(&self) -> [u8; HEADER_BLOCK_BYTES] {
        let bits = bytes_to_bits(&self.to_bytes());
        let coded = conv::encode(&bits);
        let inter = interleave(&coded);
        let pn = pn::sequence(660);
        let mut buf = vec![0u8; HEADER_BLOCK_BYTES * 8];
        for q in 0..660 {
            buf[4 + q] = inter[q] ^ pn[q];
        }
        let packed = bits_to_bytes(&buf);
        let mut out = [0u8; HEADER_BLOCK_BYTES];
        out.copy_from_slice(&packed);
        out
    }

    /// Decode the 83-byte protected block.
    pub fn decode_block(block: &[u8]) -> Option<Self> {
        if block.len() < HEADER_BLOCK_BYTES {
            return None;
        }
        let buf = bytes_to_bits(&block[..HEADER_BLOCK_BYTES]);
        let pn = pn::sequence(660);
        let mut inter = vec![0u8; 660];
        for q in 0..660 {
            inter[q] = buf[4 + q] ^ pn[q];
        }
        let coded = deinterleave(&inter);
        let (decoded, _metric) = conv::viterbi(&coded, 328);
        let bytes = bits_to_bytes(&decoded[..328]);
        Self::from_bytes(&bytes)
    }

    /// Full on-air burst after the preamble: `EA A6` + 83 bytes.
    pub fn encode_burst(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(85);
        out.extend_from_slice(&HEADER_PREFIX);
        out.extend_from_slice(&self.encode_block());
        out
    }
}

/// 24x28 block interleave: write row-major, read column-major.
pub fn interleave(coded: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(660);
    for col in 0..24 {
        for row in 0..28 {
            let i = row * 24 + col;
            if i < 660 {
                out.push(coded[i]);
            }
        }
    }
    out
}

/// Inverse of [`interleave`].
pub fn deinterleave(interleaved: &[u8]) -> Vec<u8> {
    let mut coded = vec![0u8; 660];
    let mut q = 0;
    for col in 0..24 {
        for row in 0..28 {
            let i = row * 24 + col;
            if i < 660 {
                coded[i] = interleaved[q];
                q += 1;
            }
        }
    }
    coded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calibration_header() -> Header {
        Header::new("DIRECT", "DIRECT", "CQCQCQ", "MMDVM", "TEST")
    }

    #[test]
    fn golden_header_bytes() {
        let bytes = calibration_header().to_bytes();
        assert_eq!(&bytes[..3], &[0, 0, 0]);
        assert_eq!(&bytes[39..], &[0xA9, 0x6A]);
        assert_eq!(Header::from_bytes(&bytes), Some(calibration_header()));
    }

    #[test]
    fn golden_on_air_block() {
        let block = calibration_header().encode_block();
        let expected: [u8; 83] = [
            0x80, 0xD3, 0x7C, 0xA8, 0x04, 0xC4, 0xEB, 0x84, 0x0A, 0x8A, 0xA5, 0xCA, 0xB1, 0x1F,
            0x18, 0xEB, 0x35, 0x31, 0xB6, 0x61, 0x1B, 0x6F, 0x90, 0x2D, 0x23, 0xB9, 0x2A, 0x37,
            0x36, 0xC1, 0x7C, 0x0A, 0xFF, 0x35, 0x60, 0x89, 0xA5, 0x82, 0xB0, 0x89, 0x3D, 0xD8,
            0x77, 0x0F, 0xBA, 0x55, 0xAC, 0x8E, 0x27, 0x6F, 0x79, 0xF6, 0xC7, 0xE1, 0xC8, 0x68,
            0xDE, 0xF9, 0x52, 0xEC, 0x02, 0x5D, 0x3B, 0xB5, 0xEA, 0xE2, 0xB3, 0x72, 0x20, 0x36,
            0x95, 0x9C, 0x69, 0xAD, 0x46, 0xD0, 0xAF, 0x74, 0xB7, 0xF1, 0x9A, 0x64, 0x6F,
        ];
        assert_eq!(block, expected);
        assert_eq!(Header::decode_block(&block), Some(calibration_header()));
    }

    #[test]
    fn interleave_roundtrip() {
        let data: Vec<u8> = (0..660).map(|i| (i % 3 == 0) as u8).collect();
        assert_eq!(deinterleave(&interleave(&data)), data);
    }
}
