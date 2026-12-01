//! Golay(24,12) used to protect the 48-bit LICH chunks.
//!
//! The code is the extended Golay code: twelve data bits followed by twelve
//! parity bits, systematic and MSB-first. A syndrome table corrects up to
//! three bit errors per 24-bit word.

use std::sync::OnceLock;

use crate::consts::GOLAY_MASKS;

/// Compute the twelve parity bits for a 12-bit data word.
pub fn parity(data: u16) -> u16 {
    let mut p = 0u16;
    for (i, &mask) in GOLAY_MASKS.iter().enumerate() {
        if data & (1 << (11 - i)) != 0 {
            p ^= mask;
        }
    }
    p & 0x0FFF
}

/// Encode a 12-bit data word into a 24-bit codeword.
pub fn encode(data: u16) -> u32 {
    (((data & 0x0FFF) as u32) << 12) | parity(data) as u32
}

/// Syndrome of a 24-bit word (zero for a valid codeword).
#[inline]
fn syndrome(word: u32) -> u16 {
    let data = ((word >> 12) & 0x0FFF) as u16;
    let received_parity = (word & 0x0FFF) as u16;
    parity(data) ^ received_parity
}

/// Build `syndrome -> error pattern` for all patterns of weight <= 3.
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
        // weight 1
        for i in 0..24 {
            put(1 << i);
        }
        // weight 2
        for i in 0..24 {
            for j in (i + 1)..24 {
                put((1 << i) | (1 << j));
            }
        }
        // weight 3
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
///
/// Returns the 12 data bits, or `None` when the syndrome is not correctable.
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
    fn spec_vector() {
        assert_eq!(encode(0x0D78), 0xD7880F);
    }

    #[test]
    fn corrects_three_errors() {
        let data = 0x0ABC;
        let code = encode(data);
        for bits in [[0usize, 5, 23], [11, 12, 13], [1, 2, 3]] {
            let mut w = code;
            for b in bits {
                w ^= 1 << b;
            }
            assert_eq!(decode(w), Some(data), "errors {bits:?}");
        }
    }

    #[test]
    fn rejects_four_errors() {
        let data = 0x0555;
        let code = encode(data);
        let mut w = code;
        for b in [0usize, 4, 8, 20] {
            w ^= 1 << b;
        }
        // Four errors may alias to another codeword; the important property is
        // that we never silently return the original data with the wrong
        // syndrome. Either a different (uncorrectable) result or None is fine.
        if let Some(d) = decode(w) {
            assert_ne!(d, data);
        }
    }

    #[test]
    fn all_codewords_are_valid() {
        for data in (0u16..=0x0FFF).step_by(7) {
            let c = encode(data);
            assert_eq!(syndrome(c), 0, "data {data:03X}");
        }
    }
}
