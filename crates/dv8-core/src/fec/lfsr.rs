//! Linear feedback shift registers for scramblers and pseudo-random
//! sequences.
//!
//! Several digital voice modes whiten their payloads; the mode crates own the
//! exact polynomial and bit order, this type just runs the register.

/// A Fibonacci LFSR, MSB-first.
#[derive(Debug, Clone, Copy)]
pub struct Lfsr {
    state: u32,
    poly: u32,
    mask: u32,
    len: u8,
}

impl Lfsr {
    /// Create an LFSR of `len` bits with the given polynomial (normal form,
    /// without the implicit top bit) and non-zero seed.
    pub fn new(len: u8, poly: u32, seed: u32) -> Self {
        assert!(len > 0 && len <= 32);
        let mask = if len == 32 {
            u32::MAX
        } else {
            (1u32 << len) - 1
        };
        let mut s = Self {
            state: seed & mask,
            poly: poly & mask,
            mask,
            len,
        };
        if s.state == 0 {
            s.state = 1;
        }
        s
    }

    /// Current register value.
    pub fn state(&self) -> u32 {
        self.state
    }

    /// Advance one step and return the output bit (the bit shifted out).
    #[inline]
    pub fn next_bit(&mut self) -> bool {
        let out = (self.state >> (self.len - 1)) & 1 != 0;
        let feedback = (self.state & self.poly).count_ones() & 1 != 0;
        self.state = ((self.state << 1) & self.mask) | feedback as u32;
        out
    }

    /// XOR one bit into the register output stream (scrambler helper).
    #[inline]
    pub fn apply(&mut self, bit: bool) -> bool {
        bit ^ self.next_bit()
    }

    /// Reset to a seed.
    pub fn reset(&mut self, seed: u32) {
        self.state = seed & self.mask;
        if self.state == 0 {
            self.state = 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximal_length_sequence_period() {
        // x^8 + x^4 + x^3 + x^2 + 1 (taps 0x8E) is maximal length (period 255).
        let mut l = Lfsr::new(8, 0x8e, 1);
        let mut seen = [false; 256];
        for i in 0..255 {
            assert!(!seen[l.state() as usize], "state repeated at {i}");
            seen[l.state() as usize] = true;
            l.next_bit();
        }
        // After a full period the register returns to its seed.
        assert_eq!(l.state(), 1);
    }

    #[test]
    fn apply_is_self_inverse() {
        let mut a = Lfsr::new(16, 0x1021, 0xACE1);
        let mut b = Lfsr::new(16, 0x1021, 0xACE1);
        let data = [true, false, true, true, false, false, true];
        for &bit in &data {
            let scrambled = a.apply(bit);
            assert_eq!(b.apply(scrambled), bit);
        }
    }
}
