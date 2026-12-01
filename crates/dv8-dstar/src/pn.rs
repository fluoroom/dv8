//! D-STAR header PN sequence: 7-bit LFSR, `x^7 + x^3 + 1`.

/// Generate the first `n` PN bits.
pub fn sequence(n: usize) -> Vec<u8> {
    let mut p = vec![0u8; n.max(7)];
    p[0] = 0;
    p[1] = 0;
    p[2] = 0;
    p[3] = 0;
    p[4] = 1;
    p[5] = 1;
    p[6] = 1;
    for i in 7..n {
        p[i] = p[i - 4] ^ p[i - 7];
    }
    p.truncate(n);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits_to_bytes;

    #[test]
    fn first_127_bits() {
        let p = sequence(127);
        let packed = bits_to_bytes(&p);
        assert_eq!(
            packed,
            [
                0x70, 0x4F, 0x93, 0x40, 0x64, 0x74, 0x6D, 0x30, 0x2B, 0xE7, 0x2D, 0x54, 0x5F, 0x8A,
                0x1D, 0x7F
            ]
        );
    }
}
