//! Reed-Solomon over GF(64) for the P25 link-control fields.
//!
//! P25 uses shortened RS(24,12) and RS(24,16) codes over GF(2^6) with
//! primitive polynomial 0x43, first consecutive root alpha^1 and prim 1. This
//! module implements systematic encoding and a zero-syndrome check (enough to
//! accept clean link control); it does not correct RS errors yet.

const EXP: [u8; 64] = [
    1, 2, 4, 8, 16, 32, 3, 6, 12, 24, 48, 35, 5, 10, 20, 40, 19, 38, 15, 30, 60, 59, 53, 41, 17,
    34, 7, 14, 28, 56, 51, 37, 9, 18, 36, 11, 22, 44, 27, 54, 47, 29, 58, 55, 45, 25, 50, 39, 13,
    26, 52, 43, 21, 42, 23, 46, 31, 62, 63, 61, 57, 49, 33, 0,
];

const LOG: [u8; 64] = [
    63, 0, 1, 6, 2, 12, 7, 26, 3, 32, 13, 35, 8, 48, 27, 18, 4, 24, 33, 16, 14, 52, 36, 54, 9, 45,
    49, 38, 28, 41, 19, 56, 5, 62, 25, 11, 34, 31, 17, 47, 15, 23, 53, 51, 37, 44, 55, 40, 10, 61,
    46, 30, 50, 22, 39, 43, 29, 60, 42, 21, 20, 59, 57, 58,
];

fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        EXP[(usize::from(LOG[a as usize]) + usize::from(LOG[b as usize])) % 63]
    }
}

fn bytes_to_symbols(data: &[u8], symbols: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(symbols);
    let mut bit = 0usize;
    for _ in 0..symbols {
        let mut s = 0u8;
        for _ in 0..6 {
            let b = (data[bit >> 3] >> (7 - (bit & 7))) & 1;
            s = (s << 1) | b;
            bit += 1;
        }
        out.push(s);
    }
    out
}

fn symbols_to_bytes(symbols: &[u8; 24]) -> [u8; 18] {
    let mut out = [0u8; 18];
    let mut bit = 0usize;
    for &s in symbols {
        for i in (0..6).rev() {
            if (s >> i) & 1 != 0 {
                out[bit >> 3] |= 0x80 >> (bit & 7);
            }
            bit += 1;
        }
    }
    out
}

fn generator(parity: usize) -> Vec<u8> {
    let mut g = vec![1u8];
    for i in 0..parity {
        let root = EXP[(1 + i) % 63];
        let mut next = vec![0u8; g.len() + 1];
        for (j, &c) in g.iter().enumerate() {
            next[j] ^= c;
            next[j + 1] ^= mul(c, root);
        }
        g = next;
    }
    g
}

/// Encode a shortened RS(24,12) link-control field: 9 data bytes in,
/// 18 bytes out (9 data + 9 parity).
pub fn encode_241213(data: &[u8; 9]) -> [u8; 18] {
    encode(data, 12, 12)
}

/// Encode a shortened RS(24,16) link-control field: 12 data bytes in,
/// 18 bytes out (12 data + 6 parity).
pub fn encode_24169(data: &[u8; 12]) -> [u8; 18] {
    encode(data, 16, 8)
}

fn encode(data: &[u8], data_symbols: usize, parity_symbols: usize) -> [u8; 18] {
    debug_assert_eq!(data_symbols + parity_symbols, 24);
    let mut msg = vec![0u8; 24];
    let d = bytes_to_symbols(data, data_symbols);
    msg[..data_symbols].copy_from_slice(&d);
    let g = generator(parity_symbols);
    for i in 0..data_symbols {
        let coef = msg[i];
        if coef != 0 {
            for (j, &gc) in g.iter().enumerate() {
                msg[i + j] ^= mul(gc, coef);
            }
        }
    }
    let mut cw = [0u8; 24];
    cw[..data_symbols].copy_from_slice(&d);
    cw[data_symbols..].copy_from_slice(&msg[data_symbols..]);
    symbols_to_bytes(&cw)
}

/// True when every RS syndrome is zero (a clean codeword).
pub fn syndromes_ok(data: &[u8; 18], parity_symbols: usize) -> bool {
    let cw = bytes_to_symbols(data, 24);
    for i in 0..parity_symbols {
        let root = EXP[(1 + i) % 63];
        let mut acc = 0u8;
        for &s in &cw {
            acc = mul(acc, root) ^ s;
        }
        if acc != 0 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hx(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn golden_lc1() {
        let mut data = [0u8; 9];
        data[4] = 0x78;
        data[5] = 0x9A;
        data[6] = 0x12;
        data[7] = 0x34;
        data[8] = 0x56;
        let got = encode_241213(&data);
        assert_eq!(got.as_slice(), hx("00000000789a1234568cd6501412fd9896b1"));
        assert!(syndromes_ok(&got, 12));
    }

    #[test]
    fn golden_lc2() {
        let mut data = [0u8; 12];
        data[9] = 0x80;
        let got = encode_24169(&data);
        assert_eq!(got.as_slice(), hx("000000000000000000800000acb8a49bdc75"));
        assert!(syndromes_ok(&got, 8));
    }
}
