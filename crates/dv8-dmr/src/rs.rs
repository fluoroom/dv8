//! Reed-Solomon (12,9) over GF(2^8), used for the full-LC parity.

/// GF(256) multiply with polynomial `x^8+x^4+x^3+x^2+1` (0x11D).
pub fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if b & 1 != 0 {
            p ^= a;
        }
        let hi = a & 0x80;
        a <<= 1;
        if hi != 0 {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    p
}

/// Parity matrix rows for `m8..m0`, three bytes each (ETSI-1 Table B.18).
const PARITY_ROWS: [u32; 9] = [
    0x1CBCFD, 0x893108, 0xAD4136, 0x7D7116, 0xF3A63A, 0x08837B, 0x3F6F02, 0x6C0DA7, 0x0E3840,
];

/// Compute the three parity bytes for a nine-byte LC payload.
pub fn parity(message: &[u8; 9]) -> [u8; 3] {
    let mut p = [0u8; 3];
    for (i, &byte) in message.iter().enumerate() {
        let row = PARITY_ROWS[i];
        p[0] ^= gf_mul(byte, (row >> 16) as u8);
        p[1] ^= gf_mul(byte, (row >> 8) as u8);
        p[2] ^= gf_mul(byte, row as u8);
    }
    p
}

/// Build the 12-byte codeword.
pub fn encode(message: &[u8; 9]) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[..9].copy_from_slice(message);
    out[9..].copy_from_slice(&parity(message));
    out
}

/// Verify and, if needed, correct a single symbol error in place.
pub fn check_and_correct(codeword: &mut [u8; 12]) -> bool {
    let mut message: [u8; 9] = codeword[..9].try_into().unwrap();
    let p = [codeword[9], codeword[10], codeword[11]];
    if parity(&message) == p {
        return true;
    }
    // One symbol error: try every value at every data position.
    for pos in 0..9 {
        let original = message[pos];
        for value in 0..=255u8 {
            if value == original {
                continue;
            }
            message[pos] = value;
            if parity(&message) == p {
                codeword[pos] = value;
                return true;
            }
        }
        message[pos] = original;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_lc_parity() {
        let m = [0, 0, 0, 0, 0, 0x01, 0x00, 0x00, 0x02];
        assert_eq!(parity(&m), [0x14, 0xF3, 0xFB]);
    }

    #[test]
    fn corrects_one_symbol() {
        let m = [0, 0, 0, 0, 0, 0x01, 0x00, 0x00, 0x02];
        let mut cw = encode(&m);
        cw[4] ^= 0x5A;
        assert!(check_and_correct(&mut cw));
        assert_eq!(&cw[..9], &m);
    }
}
