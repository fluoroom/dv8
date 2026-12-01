//! YSF Frame Information Channel (FICH): 48 info bits protected by Golay,
//! a K=5 convolutional code and interleaving into 25 bytes.

use crate::consts::*;
use crate::{bits_set_u32, bits_to_bytes, bits_u32, bytes_to_bits, conv, crc, golay};

/// FICH fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fich {
    /// Frame information: header/communications/terminator.
    pub fi: u8,
    /// Communication mode.
    pub cm: u8,
    /// Block number.
    pub bn: u8,
    /// Block total.
    pub bt: u8,
    /// Frame number.
    pub fn_: u8,
    /// Frame total.
    pub ft: u8,
    /// Data type.
    pub dt: u8,
    /// Mode/status.
    pub mr: u8,
    /// Low deviation flag.
    pub dev: bool,
    /// VoIP/VW flag.
    pub voip: bool,
    /// DG-ID (0..127).
    pub dgid: u8,
}

impl Fich {
    /// Pack the six information+CRC bytes.
    pub fn info_bytes(&self) -> [u8; 6] {
        let mut b = [0u8; 6];
        b[0] = ((self.fi & 0x03) << 6) | ((self.cm & 0x03) << 2) | (self.bn & 0x03);
        b[1] = ((self.bt & 0x03) << 6) | ((self.fn_ & 0x07) << 3) | (self.ft & 0x07);
        b[2] = ((self.dev as u8) << 6)
            | ((self.mr & 0x03) << 3)
            | ((self.voip as u8) << 2)
            | (self.dt & 0x03);
        b[3] = self.dgid & 0x7F;
        crc::add(&mut b);
        b
    }

    /// Parse six information+CRC bytes.
    pub fn from_info(b: &[u8; 6]) -> Option<Self> {
        if !crc::check(b) {
            return None;
        }
        Some(Self {
            fi: (b[0] >> 6) & 0x03,
            cm: (b[0] >> 2) & 0x03,
            bn: b[0] & 0x03,
            bt: (b[1] >> 6) & 0x03,
            fn_: (b[1] >> 3) & 0x07,
            ft: b[1] & 0x07,
            dt: b[2] & 0x03,
            mr: (b[2] >> 3) & 0x03,
            dev: b[2] & 0x40 != 0,
            voip: b[2] & 0x04 != 0,
            dgid: b[3] & 0x7F,
        })
    }

    /// Encode to the 25 on-air FICH bytes (after the sync).
    pub fn encode(&self) -> [u8; FICH_BYTES] {
        let info = self.info_bytes();
        let info_bits = bytes_to_bits(&info);
        debug_assert_eq!(info_bits.len(), 48);

        let mut golay_bits = Vec::with_capacity(96);
        for w in 0..4 {
            let data = bits_u32(&info_bits, w * 12, 12) as u16;
            let code = golay::encode(data);
            let mut word = [0u8; 24];
            bits_set_u32(&mut word, 0, 24, code);
            golay_bits.extend_from_slice(&word);
        }
        let coded = conv::encode(&golay_bits);
        debug_assert_eq!(coded.len(), 200);

        let mut out = [0u8; 200];
        for i in 0..100 {
            let n = 40 * (i % 5) + 2 * (i / 5);
            out[n] = coded[2 * i];
            out[n + 1] = coded[2 * i + 1];
        }
        let packed = bits_to_bytes(&out);
        let mut bytes = [0u8; FICH_BYTES];
        bytes.copy_from_slice(&packed[..FICH_BYTES]);
        bytes
    }

    /// Decode 25 on-air FICH bytes.
    pub fn decode(bytes: &[u8; FICH_BYTES]) -> Option<Self> {
        let bits = bytes_to_bits(bytes);
        let mut coded = [0u8; FICH_BITS];
        for i in 0..100 {
            let n = 40 * (i % 5) + 2 * (i / 5);
            coded[2 * i] = bits[n];
            coded[2 * i + 1] = bits[n + 1];
        }
        let conf = vec![1u8; 200];
        let (decoded, _metric) = conv::viterbi(&coded, &conf, 96);
        let mut info_bits = vec![0u8; 48];
        for w in 0..4 {
            let code = bits_u32(&decoded, w * 24, 24);
            let data = golay::decode(code)?;
            bits_set_u32(&mut info_bits, w * 12, 12, data as u32);
        }
        let info = bits_to_bytes(&info_bits);
        let info: [u8; 6] = info.try_into().ok()?;
        Self::from_info(&info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Fich {
        Fich {
            fi: FI_HEADER,
            cm: CM_GROUP1,
            bn: 0,
            bt: 0,
            fn_: 0,
            ft: 0,
            dt: DT_VD_MODE1,
            mr: MR_NOT_BUSY,
            dev: false,
            voip: false,
            dgid: 0,
        }
    }

    #[test]
    fn golden_header_fich() {
        // Generated with MMDVMHost's YSFFICH encoder.
        let expected = [
            0x00, 0x02, 0xCC, 0x4C, 0xE1, 0x00, 0x00, 0x20, 0x47, 0x62, 0x00, 0x0E, 0x83, 0xE6,
            0x13, 0x00, 0x04, 0x32, 0xE6, 0xEC, 0x00, 0x04, 0x53, 0xF6, 0xF4,
        ];
        assert_eq!(header().encode(), expected);
        assert_eq!(Fich::decode(&expected), Some(header()));
    }

    #[test]
    fn golden_communications_fich() {
        let f = Fich {
            fi: FI_COMMUNICATIONS,
            cm: 0,
            bn: 2,
            bt: 1,
            fn_: 3,
            ft: 5,
            dt: 0,
            mr: MR_BUSY,
            dev: true,
            voip: true,
            dgid: 42,
        };
        let expected = [
            0x3A, 0x0E, 0x5B, 0x40, 0x58, 0xFA, 0x75, 0x1A, 0x8D, 0x37, 0x5F, 0x8E, 0xDA, 0x26,
            0xB1, 0x5A, 0xC5, 0x8C, 0xA9, 0xCB, 0x96, 0x5D, 0xB5, 0x30, 0x54,
        ];
        assert_eq!(f.encode(), expected);
        assert_eq!(Fich::decode(&expected), Some(f));
    }

    #[test]
    fn corrupted_fich_is_rejected() {
        let mut b = header().encode();
        for i in 0..25 {
            b[i] ^= 0xFF;
        }
        assert!(Fich::decode(&b).is_none());
    }
}
