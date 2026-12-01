//! Golay(24,12) for FICH and CSD protection. Same code as M17's LICH.

use std::sync::OnceLock;

const MASKS: [u16; 12] = [
    0xC75, 0x63B, 0xF68, 0x7B4, 0x3DA, 0xD99, 0x6CD, 0x367, 0xDC6, 0xA97, 0x93E, 0x8EB,
];

/// Twelve parity bits for a 12-bit data word.
pub fn parity(data: u16) -> u16 {
    let mut p = 0u16;
    for (i, &mask) in MASKS.iter().enumerate() {
        if data & (1 << (11 - i)) != 0 {
            p ^= mask;
        }
    }
    p & 0x0FFF
}

/// Encode a 12-bit word into a 24-bit systematic codeword.
pub fn encode(data: u16) -> u32 {
    (((data & 0x0FFF) as u32) << 12) | parity(data) as u32
}

#[inline]
fn syndrome(word: u32) -> u16 {
    let data = ((word >> 12) & 0x0FFF) as u16;
    let received = (word & 0x0FFF) as u16;
    parity(data) ^ received
}

fn table() -> &'static Vec<u32> {
    static TABLE: OnceLock<Vec<u32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = vec![u32::MAX; 4096];
        t[0] = 0;
        let mut put = |pattern: u32| {
            let s = syndrome(pattern) as usize;
            if t[s] == u32::MAX {
                t[s] = pattern;
            }
        };
        for i in 0..24 {
            put(1 << i);
        }
        for i in 0..24 {
            for j in (i + 1)..24 {
                put((1 << i) | (1 << j));
            }
        }
        for i in 0..24 {
            for j in (i + 1)..24 {
                for k in (j + 1)..24 {
                    put((1 << i) | (1 << j) | (1 << k));
                }
            }
        }
        t
    })
}

/// Decode a 24-bit word, correcting up to three errors.
pub fn decode(word: u32) -> Option<u16> {
    let s = syndrome(word) as usize;
    let err = table()[s];
    if err == u32::MAX {
        return None;
    }
    let corrected = word ^ err;
    if syndrome(corrected) != 0 {
        return None;
    }
    Some(((corrected >> 12) & 0x0FFF) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector() {
        assert_eq!(encode(0x0D78), 0xD7880F);
    }

    #[test]
    fn corrects_three() {
        let code = encode(0x0ABC);
        for bits in [[0usize, 5, 23], [11, 12, 13]] {
            let mut w = code;
            for b in bits {
                w ^= 1 << b;
            }
            assert_eq!(decode(w), Some(0x0ABC));
        }
    }
}
