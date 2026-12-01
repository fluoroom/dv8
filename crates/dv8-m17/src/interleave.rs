//! QPP interleaving for the 368 payload bits.
//!
//! `pi(i) = (45i + 92i^2) mod 368`. With these coefficients the permutation is
//! an involution, so the same table serves both directions.

use std::sync::OnceLock;

/// Size of the M17 payload in bits.
pub const LEN: usize = 368;

/// The permutation table.
pub fn table() -> &'static [u16; LEN] {
    static TABLE: OnceLock<[u16; LEN]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0u16; LEN];
        for (i, slot) in t.iter_mut().enumerate() {
            let i = i as u32;
            *slot = ((45 * i + 92 * i * i) % 368) as u16;
        }
        t
    })
}

/// Interleave: `out[pi(i)] = input[i]`.
pub fn interleave(input: &[u8]) -> Vec<u8> {
    let t = table();
    let mut out = vec![0u8; LEN];
    for i in 0..LEN {
        out[t[i] as usize] = input[i];
    }
    out
}

/// Deinterleave. The permutation is an involution, so this is identical to
/// [`interleave`].
pub fn deinterleave(input: &[u8]) -> Vec<u8> {
    interleave(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_an_involution() {
        let t = table();
        for i in 0..LEN {
            assert_eq!(t[t[i] as usize], i as u16);
        }
    }

    #[test]
    fn roundtrip() {
        // Alternate long runs: the QPP preserves index parity, so a plain
        // 0101 pattern is invariant and would make a useless test.
        let data: Vec<u8> = (0..LEN).map(|i| ((i % 7) < 3) as u8).collect();
        let inter = interleave(&data);
        let back = deinterleave(&inter);
        assert_eq!(back, data);
        assert_ne!(inter, data);
    }

    #[test]
    fn first_entries() {
        // From the spec model: 0, 137, 90, 227, 180, 317, 270, 39, 360, 129.
        let t = table();
        assert_eq!(&t[..10], &[0u16, 137, 90, 227, 180, 317, 270, 39, 360, 129]);
    }
}
