//! Golay(20,8) used by the 20-bit SLOT PDU.
//!
//! Shortened extended Golay: eight information bits, twelve parity bits,
//! generator `x^11+x^10+x^6+x^5+x^4+x^2+1`.

const MASKS: [u16; 12] = [
    0xC75, 0x63B, 0xF68, 0x7B4, 0x3DA, 0xD99, 0x6CD, 0x367, 0xDC6, 0xA97, 0x93E, 0x8EB,
];

/// Compute the twelve parity bits for a 12-bit data word.
pub fn parity(data: u16) -> u16 {
    let mut p = 0u16;
    for (i, &mask) in MASKS.iter().enumerate() {
        if data & (1 << (11 - i)) != 0 {
            p ^= mask;
        }
    }
    p & 0x0FFF
}

/// Encode eight information bits into the 20-bit SLOT codeword.
pub fn encode(info: u8) -> u32 {
    ((info as u32) << 12) | parity(info as u16) as u32
}

/// Decode a 20-bit SLOT codeword, correcting one bit error.
pub fn decode(word: u32) -> Option<u8> {
    let word = word & 0x000F_FFFF;
    let info = (word >> 12) as u8;
    if encode(info) == word {
        return Some(info);
    }
    for flip in 0..20 {
        let candidate = word ^ (1 << flip);
        let info = (candidate >> 12) as u8;
        if encode(info) == candidate {
            return Some(info);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_slot_words() {
        // From the DMR spec / MMDVM bursts.
        assert_eq!(encode(0x09), 0x0952D);
        assert_eq!(encode(0x12), 0x12A59);
        assert_eq!(encode(0x11), 0x11B8C);
    }

    #[test]
    fn roundtrip_and_correction() {
        for info in [0u8, 1, 0x12, 0x55, 0xFF] {
            let code = encode(info);
            assert_eq!(decode(code), Some(info));
            assert_eq!(decode(code ^ (1 << 7)), Some(info));
        }
    }
}
