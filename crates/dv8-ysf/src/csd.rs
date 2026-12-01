//! CSD (callsign data) channel: 20 bytes of callsigns protected by a K=5 code
//! and interleaved into 45 bytes, split across the five data chunks of a frame.

use crate::consts::*;
use crate::{bits_to_bytes, bytes_to_bits, conv, crc};

/// Two ten-character callsigns carried by a CSD block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Csd {
    /// Destination callsign (ten bytes, space padded).
    pub dest: [u8; CALLSIGN_LEN],
    /// Source callsign (ten bytes, space padded).
    pub src: [u8; CALLSIGN_LEN],
}

impl Csd {
    /// Build from strings, truncating and space padding to ten characters.
    pub fn new(dest: &str, src: &str) -> Self {
        Self {
            dest: field(dest),
            src: field(src),
        }
    }

    /// Destination as a trimmed string.
    pub fn dest_str(&self) -> &str {
        trimmed(&self.dest)
    }

    /// Source as a trimmed string.
    pub fn src_str(&self) -> &str {
        trimmed(&self.src)
    }

    /// Pack the 20-byte plaintext.
    pub fn data(&self) -> [u8; 20] {
        let mut out = [0u8; 20];
        out[..10].copy_from_slice(&self.dest);
        out[10..].copy_from_slice(&self.src);
        out
    }

    /// Build from a 20-byte plaintext.
    pub fn from_data(data: &[u8; 20]) -> Self {
        let mut dest = [b' '; 10];
        let mut src = [b' '; 10];
        dest.copy_from_slice(&data[..10]);
        src.copy_from_slice(&data[10..]);
        Self { dest, src }
    }

    /// Encode into the 45-byte interleaved CSD block.
    pub fn encode_block(&self) -> [u8; 45] {
        encode_block(&self.data())
    }

    /// Decode a 45-byte interleaved CSD block.
    pub fn decode_block(block: &[u8; 45]) -> Option<Self> {
        decode_block(block).map(|d| Self::from_data(&d))
    }
}

fn field(s: &str) -> [u8; CALLSIGN_LEN] {
    let mut out = [b' '; CALLSIGN_LEN];
    let bytes = s.as_bytes();
    let n = bytes.len().min(CALLSIGN_LEN);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

fn trimmed(bytes: &[u8]) -> &str {
    let end = bytes
        .iter()
        .rposition(|&b| b != b' ' && b != 0)
        .map(|i| i + 1)
        .unwrap_or(0);
    std::str::from_utf8(&bytes[..end]).unwrap_or("")
}

#[inline]
fn interleave_index(i: usize) -> usize {
    40 * (i % 9) + 2 * (i / 9)
}

/// Encode a 20-byte plaintext into 45 interleaved bytes.
pub fn encode_block(data: &[u8; 20]) -> [u8; 45] {
    let mut out = [0u8; 23];
    for i in 0..20 {
        out[i] = data[i] ^ WHITENING[i];
    }
    crc::add(&mut out[..22]);
    out[22] = 0;

    let info = bytes_to_bits(&out);
    let coded = conv::encode(&info[..176]);
    debug_assert_eq!(coded.len(), 360);

    let mut bits = [0u8; 360];
    for i in 0..180 {
        let n = interleave_index(i);
        bits[n] = coded[2 * i];
        bits[n + 1] = coded[2 * i + 1];
    }
    let packed = bits_to_bytes(&bits);
    let mut block = [0u8; 45];
    block.copy_from_slice(&packed[..45]);
    block
}

/// Decode a 45-byte interleaved block to its 20-byte plaintext.
pub fn decode_block(block: &[u8; 45]) -> Option<[u8; 20]> {
    let bits = bytes_to_bits(block);
    let mut coded = [0u8; 360];
    for i in 0..180 {
        let n = interleave_index(i);
        coded[2 * i] = bits[n];
        coded[2 * i + 1] = bits[n + 1];
    }
    let conf = vec![1u8; 360];
    let (decoded, _metric) = conv::viterbi(&coded, &conf, 176);
    let bytes = bits_to_bytes(&decoded[..176]);
    let mut out = [0u8; 22];
    out.copy_from_slice(&bytes[..22]);
    if !crc::check(&out) {
        return None;
    }
    let mut data = [0u8; 20];
    for i in 0..20 {
        data[i] = out[i] ^ WHITENING[i];
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Extracted from a 120-byte header frame generated with MMDVMHost's
    // CYSFPayload::writeHeader for CSD1="DEST123456"/"SRC1234567" and
    // CSD2="UPLINK1234"/"DNLINK1234".
    const CSD1: [u8; 45] = [
        0xDF, 0x75, 0x8F, 0x96, 0xCE, 0x82, 0x29, 0x8F, 0xDE, 0x03, 0x23, 0xF9, 0x03, 0xE5, 0x26,
        0x20, 0x08, 0x9E, 0x69, 0xB3, 0x1D, 0x18, 0xF2, 0x76, 0x73, 0x54, 0xB7, 0x95, 0x9E, 0x8B,
        0x27, 0x93, 0x09, 0xFF, 0x93, 0x14, 0x08, 0xB6, 0xED, 0xE5, 0x64, 0x88, 0x4D, 0x5C, 0x53,
    ];
    const CSD2: [u8; 45] = [
        0xC7, 0x29, 0x6B, 0xF4, 0x66, 0xA0, 0xAE, 0xFC, 0x89, 0x2B, 0x28, 0x5C, 0xF9, 0xEB, 0x53,
        0xFE, 0xA3, 0x81, 0x3B, 0x7D, 0x7A, 0x44, 0xDB, 0xB5, 0x72, 0x2C, 0x57, 0x94, 0x7E, 0x73,
        0xB2, 0x60, 0xCE, 0x4C, 0xF6, 0x24, 0x06, 0xD9, 0x33, 0x5E, 0x00, 0xC0, 0x0D, 0x0B, 0x8B,
    ];

    #[test]
    fn golden_csd1() {
        let c = Csd::new("DEST123456", "SRC1234567");
        assert_eq!(c.encode_block(), CSD1);
        assert_eq!(Csd::decode_block(&CSD1), Some(c));
    }

    #[test]
    fn golden_csd2() {
        let c = Csd::new("UPLINK1234", "DNLINK1234");
        assert_eq!(c.encode_block(), CSD2);
        assert_eq!(Csd::decode_block(&CSD2), Some(c));
    }

    #[test]
    fn short_callsigns_roundtrip() {
        let c = Csd::new("N0CALL", "W1AW");
        let b = c.encode_block();
        let d = Csd::decode_block(&b).unwrap();
        assert_eq!(d.src_str(), "W1AW");
        assert_eq!(d.dest_str(), "N0CALL");
    }
}
