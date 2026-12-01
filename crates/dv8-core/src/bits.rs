//! Bit vector helpers.
//!
//! All digital voice frames are defined in bits, MSB-first, which does not
//! always line up with bytes. These helpers are the single place where that
//! convention lives so mode crates cannot accidentally disagree.

/// Read bit `i` (MSB-first) from a byte slice. Out of range reads are false.
#[inline]
pub fn get(data: &[u8], i: usize) -> bool {
    let byte = i / 8;
    if byte >= data.len() {
        return false;
    }
    (data[byte] >> (7 - (i % 8))) & 1 != 0
}

/// Write bit `i` (MSB-first). Out of range writes are ignored.
#[inline]
pub fn set(data: &mut [u8], i: usize, value: bool) {
    let byte = i / 8;
    if byte >= data.len() {
        return;
    }
    let mask = 1u8 << (7 - (i % 8));
    if value {
        data[byte] |= mask;
    } else {
        data[byte] &= !mask;
    }
}

/// Read `n` bits starting at `start`, MSB-first, into a u32 (n <= 32).
pub fn get_u32(data: &[u8], start: usize, n: usize) -> u32 {
    debug_assert!(n <= 32);
    let mut v = 0u32;
    for i in 0..n {
        v = (v << 1) | get(data, start + i) as u32;
    }
    v
}

/// Write the low `n` bits of `value` at `start`, MSB-first.
pub fn set_u32(data: &mut [u8], start: usize, n: usize, value: u32) {
    for i in 0..n {
        let bit = (value >> (n - 1 - i)) & 1 != 0;
        set(data, start + i, bit);
    }
}

/// Pack a slice of 0/1 bytes into packed bytes, MSB-first.
pub fn pack(bits: &[u8], out: &mut [u8]) {
    for b in out.iter_mut() {
        *b = 0;
    }
    for (i, &b) in bits.iter().enumerate() {
        if b & 1 != 0 {
            set(out, i, true);
        }
    }
}

/// Unpack bytes into 0/1 bytes, MSB-first.
pub fn unpack(data: &[u8], nbits: usize, out: &mut [u8]) {
    for (i, o) in out.iter_mut().enumerate().take(nbits) {
        *o = get(data, i) as u8;
    }
}

/// Number of whole bytes needed for `nbits` bits.
#[inline]
pub const fn bytes_for(nbits: usize) -> usize {
    (nbits + 7) / 8
}

/// Count differing bits between two equal-length bit slices.
pub fn hamming_distance(a: &[u8], b: &[u8]) -> u32 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x ^ y).count_ones())
        .sum()
}

/// Reverse the bit order inside one byte.
#[inline]
pub fn reverse_bits(mut b: u8) -> u8 {
    b = (b & 0xF0) >> 4 | (b & 0x0F) << 4;
    b = (b & 0xCC) >> 2 | (b & 0x33) << 2;
    b = (b & 0xAA) >> 1 | (b & 0x55) << 1;
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_roundtrip() {
        let mut buf = [0u8; 4];
        for i in 0..32 {
            set(&mut buf, i, i % 3 == 0);
        }
        for i in 0..32 {
            assert_eq!(get(&buf, i), i % 3 == 0, "bit {i}");
        }
    }

    #[test]
    fn u32_fields() {
        let mut buf = [0u8; 8];
        set_u32(&mut buf, 3, 13, 0x1abc);
        assert_eq!(get_u32(&buf, 3, 13), 0x1abc);
        // Bits outside the field are untouched.
        assert_eq!(get_u32(&buf, 0, 3), 0);
        assert_eq!(get_u32(&buf, 16, 8), 0);
    }

    #[test]
    fn out_of_range_is_safe() {
        let mut buf = [0u8; 1];
        set(&mut buf, 100, true);
        assert!(!get(&buf, 100));
        assert!(!get(&buf, 9999));
    }

    #[test]
    fn packing() {
        let bits = [1u8, 0, 1, 1, 0, 0, 0, 1, 1, 0];
        let mut packed = [0u8; 2];
        pack(&bits, &mut packed);
        assert_eq!(packed[0], 0b1011_0001);
        assert_eq!(packed[1], 0b1000_0000);
        let mut back = [0u8; 10];
        unpack(&packed, 10, &mut back);
        assert_eq!(back, bits);
    }

    #[test]
    fn reverse() {
        assert_eq!(reverse_bits(0b1000_0001), 0b1000_0001);
        assert_eq!(reverse_bits(0b1100_0000), 0b0000_0011);
    }
}
