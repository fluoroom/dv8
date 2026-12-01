//! M17 Link Setup Frame (LSF): 240 bits including a CRC-16/M17.

use dv8_core::fec::{Crc, CrcParams};
use dv8_core::{Callsign, Text};

use crate::callsign;

/// CRC-16/M17 parameters: poly 0x5935, init 0xFFFF.
pub const CRC: Crc = Crc::new(CrcParams::msb(16, 0x5935, 0xFFFF, 0x0000));

/// Length of a packed LSF in bytes.
pub const LEN: usize = 30;

/// Link setup information carried by every M17 transmission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lsf {
    /// Destination station or `@ALL`.
    pub dst: Callsign,
    /// Source station.
    pub src: Callsign,
    /// 16-bit TYPE field (stream/packet, data type, encryption, CAN).
    pub type_: u16,
    /// 14-byte META field (text, GNSS, extended callsign data or nonce).
    pub meta: [u8; 14],
}

impl Default for Lsf {
    fn default() -> Self {
        Self {
            dst: Callsign::new("@ALL").unwrap(),
            src: Callsign::new("N0CALL").unwrap(),
            type_: 0x0005,
            meta: [0; 14],
        }
    }
}

impl Lsf {
    /// Build an LSF with a text META block (control `0x11`, up to 13 bytes).
    pub fn with_text(dst: Callsign, src: Callsign, type_: u16, text: &str) -> Self {
        let mut meta = [0u8; 14];
        let bytes = text.as_bytes();
        let n = bytes.len().min(13);
        meta[0] = 0x11;
        meta[1..1 + n].copy_from_slice(&bytes[..n]);
        for b in &mut meta[1 + n..] {
            *b = b' ';
        }
        Self {
            dst,
            src,
            type_,
            meta,
        }
    }

    /// True when the TYPE field says "stream".
    pub fn is_stream(&self) -> bool {
        self.type_ & 1 != 0
    }

    /// Stream data type: 0 reserved, 1 data, 2 voice 3200, 3 voice+data 1600.
    pub fn data_type(&self) -> u8 {
        ((self.type_ >> 1) & 0x03) as u8
    }

    /// True when this LSF announces 3200 bps Codec2 voice.
    pub fn is_voice(&self) -> bool {
        self.is_stream() && self.data_type() == 2
    }

    /// Pack to 30 bytes with the CRC appended.
    pub fn to_bytes(&self) -> [u8; LEN] {
        let mut b = [0u8; LEN];
        put48(&mut b, 0, callsign::encode(self.dst.as_str()));
        put48(&mut b, 6, callsign::encode(self.src.as_str()));
        b[12..14].copy_from_slice(&self.type_.to_be_bytes());
        b[14..28].copy_from_slice(&self.meta);
        let crc = CRC.compute(&b[..28]);
        b[28..30].copy_from_slice(&(crc as u16).to_be_bytes());
        b
    }

    /// Unpack 30 bytes and verify the CRC over the whole frame.
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < LEN || CRC.compute(&b[..LEN]) != 0 {
            return None;
        }
        Some(Self {
            dst: callsign::decode(get48(b, 0)),
            src: callsign::decode(get48(b, 6)),
            type_: u16::from_be_bytes([b[12], b[13]]),
            meta: b[14..28].try_into().ok()?,
        })
    }

    /// Decode the text META block, if present.
    pub fn text(&self) -> Text {
        if self.meta[0] & 0xF0 == 0 {
            return Text::EMPTY;
        }
        let bytes = &self.meta[1..];
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let mut s = &bytes[..end];
        while s.last() == Some(&b' ') {
            s = &s[..s.len() - 1];
        }
        Text::from_bytes(s)
    }
}

fn put48(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 6].copy_from_slice(&v.to_be_bytes()[2..8]);
}

fn get48(b: &[u8], off: usize) -> u64 {
    let mut v = [0u8; 8];
    v[2..].copy_from_slice(&b[off..off + 6]);
    u64::from_be_bytes(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_vectors() {
        assert_eq!(CRC.compute(b""), 0xFFFF);
        assert_eq!(CRC.compute(b"A"), 0x206E);
        assert_eq!(CRC.compute(b"123456789"), 0x772B);
        let all: Vec<u8> = (0u8..=255).collect();
        assert_eq!(CRC.compute(&all), 0x1C31);
    }

    #[test]
    fn golden_lsf_vector() {
        let lsf = Lsf {
            dst: Callsign::new("M17-REF").unwrap(),
            src: Callsign::new("N0CALL").unwrap(),
            type_: 0x0005,
            meta: {
                let mut m = [b' '; 14];
                m[0] = 0x11;
                m[1..9].copy_from_slice(b"M17 TEST");
                m
            },
        };
        let bytes = lsf.to_bytes();
        assert_eq!(
            bytes,
            [
                0x00, 0x05, 0xDA, 0x40, 0x9A, 0xED, 0x00, 0x00, 0x4B, 0x13, 0xD1, 0x06, 0x00, 0x05,
                0x11, 0x4D, 0x31, 0x37, 0x20, 0x54, 0x45, 0x53, 0x54, 0x20, 0x20, 0x20, 0x20, 0x20,
                0x61, 0xC2
            ]
        );
        assert_eq!(lsf.text().as_str(), "M17 TEST");
        assert_eq!(Lsf::from_bytes(&bytes), Some(lsf));
        assert_eq!(lsf.data_type(), 2);
        assert!(lsf.is_voice());
    }

    #[test]
    fn corruption_is_rejected() {
        let mut bytes = Lsf::default().to_bytes();
        bytes[5] ^= 0x01;
        assert!(Lsf::from_bytes(&bytes).is_none());
    }
}
