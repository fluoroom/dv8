//! Fixed 368-bit M17 payload randomizer.
//!
//! This is a constant table from the specification, not an LFSR. It is applied
//! after interleaving on TX and before deinterleaving on RX, and never to the
//! sync word, preamble or EoT.

use crate::consts::RANDOMIZER;

/// XOR the randomizer into a 368-bit (0/1) payload in place.
pub fn apply(bits: &mut [u8]) {
    for (i, b) in bits.iter_mut().enumerate().take(368) {
        let byte = RANDOMIZER[i / 8];
        let bit = (byte >> (7 - (i % 8))) & 1;
        *b ^= bit;
    }
}

/// XOR the randomizer into a 368-bit payload held as packed bytes.
pub fn apply_bytes(payload: &mut [u8; 46]) {
    let mut bits = crate::bytes_to_bits(payload);
    apply(&mut bits);
    let packed = crate::bits_to_bytes(&bits);
    payload.copy_from_slice(&packed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn involution() {
        let mut bits: Vec<u8> = (0..368).map(|i| (i % 7 == 0) as u8).collect();
        let original = bits.clone();
        apply(&mut bits);
        assert_ne!(bits, original);
        apply(&mut bits);
        assert_eq!(bits, original);
    }

    #[test]
    fn first_bits_match_table() {
        let mut bits = vec![0u8; 368];
        apply(&mut bits);
        // Table starts D6 = 1101 0110.
        assert_eq!(&bits[..8], &[1, 1, 0, 1, 0, 1, 1, 0]);
    }
}
