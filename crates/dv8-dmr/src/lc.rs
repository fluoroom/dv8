//! Full link control (LC) and its Reed-Solomon protected 96-bit payload.

use crate::rs;
use crate::u64_bits;

/// Data-type CRC masks (ETSI-1 Table B.21).
pub const MASK_VOICE_LC: u32 = 0x96_96_96;
/// Terminator with LC.
pub const MASK_TERMINATOR: u32 = 0x99_99_99;

/// A 72-bit DMR full link control message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lc {
    /// Protect flag.
    pub pf: bool,
    /// Reserved bit.
    pub r: bool,
    /// Full link control opcode (0x00 group voice, 0x03 unit-to-unit).
    pub flco: u8,
    /// Feature set ID.
    pub fid: u8,
    /// Service options.
    pub so: u8,
    /// Destination address (24-bit talkgroup or radio ID).
    pub dst: u32,
    /// Source address (24-bit radio ID).
    pub src: u32,
}

impl Lc {
    /// Build a group-voice LC.
    pub fn group_voice(dst: u32, src: u32) -> Self {
        Self {
            flco: 0x00,
            dst: dst & 0x00FF_FFFF,
            src: src & 0x00FF_FFFF,
            ..Self::default()
        }
    }

    /// Pack the 72 LC bits into nine bytes.
    pub fn to_bytes(&self) -> [u8; 9] {
        let mut out = [0u8; 9];
        out[0] = ((self.pf as u8) << 7) | ((self.r as u8) << 6) | (self.flco & 0x3F);
        out[1] = self.fid;
        out[2] = self.so;
        out[3] = (self.dst >> 16) as u8;
        out[4] = (self.dst >> 8) as u8;
        out[5] = self.dst as u8;
        out[6] = (self.src >> 16) as u8;
        out[7] = (self.src >> 8) as u8;
        out[8] = self.src as u8;
        out
    }

    /// Unpack nine bytes.
    pub fn from_bytes(data: &[u8; 9]) -> Self {
        Self {
            pf: data[0] & 0x80 != 0,
            r: data[0] & 0x40 != 0,
            flco: data[0] & 0x3F,
            fid: data[1],
            so: data[2],
            dst: ((data[3] as u32) << 16) | ((data[4] as u32) << 8) | data[5] as u32,
            src: ((data[6] as u32) << 16) | ((data[7] as u32) << 8) | data[8] as u32,
        }
    }

    /// Build the 12-byte RS codeword, with the data-type mask applied to the
    /// parity bytes (as transmitted inside BPTC).
    pub fn to_codeword(&self, mask: u32) -> [u8; 12] {
        let mut cw = rs::encode(&self.to_bytes());
        cw[9] ^= (mask >> 16) as u8;
        cw[10] ^= (mask >> 8) as u8;
        cw[11] ^= mask as u8;
        cw
    }

    /// Verify and decode a 12-byte masked codeword.
    pub fn from_codeword(masked: &[u8; 12], mask: u32) -> Option<Self> {
        let mut cw = *masked;
        cw[9] ^= (mask >> 16) as u8;
        cw[10] ^= (mask >> 8) as u8;
        cw[11] ^= mask as u8;
        if !rs::check_and_correct(&mut cw) {
            return None;
        }
        let msg: [u8; 9] = cw[..9].try_into().ok()?;
        Some(Self::from_bytes(&msg))
    }

    /// Pack the 96-bit codeword into bits.
    pub fn to_bits(&self, mask: u32) -> Vec<u8> {
        let cw = self.to_codeword(mask);
        let mut bits = Vec::with_capacity(96);
        for b in cw {
            bits.extend(u64_bits(b as u64, 8));
        }
        bits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_lc_codeword() {
        let lc = Lc::group_voice(0x000001, 0x000002);
        assert_eq!(lc.to_bytes(), [0, 0, 0, 0, 0, 1, 0, 0, 2]);
        let cw = lc.to_codeword(0);
        assert_eq!(cw, [0, 0, 0, 0, 0, 1, 0, 0, 2, 0x14, 0xF3, 0xFB]);
        let masked = lc.to_codeword(MASK_VOICE_LC);
        assert_eq!(&masked[9..], &[0x82, 0x65, 0x6D]);
        assert_eq!(Lc::from_codeword(&masked, MASK_VOICE_LC), Some(lc));
    }
}
