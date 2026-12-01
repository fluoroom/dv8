//! Generic bit-oriented CRC.
//!
//! Digital voice modes specify their CRCs over bit fields, not bytes, and with
//! non-standard polynomials, so this implementation is bit-serial and
//! parameterised rather than table driven.

/// Parameters of a CRC.
#[derive(Debug, Clone, Copy)]
pub struct CrcParams {
    /// Register width in bits (1..=32).
    pub width: u8,
    /// Generator polynomial *without* the implicit top bit, in normal
    /// (MSB-first) form.
    pub poly: u32,
    /// Initial register value.
    pub init: u32,
    /// Reflect input bytes (LSB first).
    pub refin: bool,
    /// Reflect the output register (unused by bit-serial API but kept for
    /// documentation).
    pub refout: bool,
    /// Final XOR value.
    pub xorout: u32,
}

impl CrcParams {
    /// Shorthand constructor for the common MSB-first, non-reflected case.
    pub const fn msb(width: u8, poly: u32, init: u32, xorout: u32) -> Self {
        Self {
            width,
            poly,
            init,
            refin: false,
            refout: false,
            xorout,
        }
    }
}

/// A configured CRC engine.
#[derive(Debug, Clone, Copy)]
pub struct Crc {
    p: CrcParams,
    mask: u32,
    top: u32,
}

impl Crc {
    /// Build from parameters.
    pub const fn new(p: CrcParams) -> Self {
        let mask = if p.width >= 32 {
            u32::MAX
        } else {
            (1u32 << p.width) - 1
        };
        let top = 1u32 << (p.width - 1);
        Self { p, mask, top }
    }

    /// Initial register value.
    #[inline]
    pub const fn init(&self) -> u32 {
        self.p.init & self.mask
    }

    /// Push one bit (MSB-first convention).
    #[inline]
    pub fn push_bit(&self, reg: u32, bit: bool) -> u32 {
        let fb = ((reg & self.top) != 0) ^ bit;
        let mut r = (reg << 1) & self.mask;
        if fb {
            r ^= self.p.poly & self.mask;
        }
        r
    }

    /// Compute the CRC over `data`, MSB-first, without reflection.
    pub fn compute(&self, data: &[u8]) -> u32 {
        let mut reg = self.init();
        for &b in data {
            let byte = if self.p.refin {
                crate::bits::reverse_bits(b)
            } else {
                b
            };
            for i in 0..8 {
                reg = self.push_bit(reg, (byte >> (7 - i)) & 1 != 0);
            }
        }
        self.finish(reg)
    }

    #[inline]
    fn finish(&self, reg: u32) -> u32 {
        let mut v = (reg ^ self.p.xorout) & self.mask;
        if self.p.refout {
            v = reverse_width(v, self.p.width);
        }
        v
    }

    /// Compute the CRC over the first `nbits` bits of `data`, MSB-first.
    pub fn compute_bits(&self, data: &[u8], nbits: usize) -> u32 {
        let mut reg = self.init();
        for i in 0..nbits {
            reg = self.push_bit(reg, crate::bits::get(data, i));
        }
        self.finish(reg)
    }

    /// Compute over a slice of 0/1 bytes.
    pub fn compute_bit_slice(&self, bits: &[u8]) -> u32 {
        let mut reg = self.init();
        for &b in bits {
            reg = self.push_bit(reg, b & 1 != 0);
        }
        self.finish(reg)
    }

    /// Append the CRC of `nbits` payload bits at position `nbits`, MSB-first.
    pub fn append_bits(&self, data: &mut [u8], nbits: usize) {
        let crc = self.compute_bits(data, nbits);
        crate::bits::set_u32(data, nbits, self.p.width as usize, crc);
    }

    /// Verify a CRC stored immediately after `nbits` payload bits.
    pub fn check_bits(&self, data: &[u8], nbits: usize) -> bool {
        let stored = crate::bits::get_u32(data, nbits, self.p.width as usize);
        stored == self.compute_bits(data, nbits)
    }

    /// Width in bits.
    pub const fn width(&self) -> u8 {
        self.p.width
    }
}

#[inline]
fn reverse_width(mut v: u32, n: u8) -> u32 {
    let mut r = 0u32;
    for _ in 0..n {
        r = (r << 1) | (v & 1);
        v >>= 1;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    // The standard CRC-8/SMBUS (poly 0x07, init 0, no reflection, xorout 0).
    const CRC8: Crc = Crc::new(CrcParams::msb(8, 0x07, 0x00, 0x00));

    #[test]
    fn crc8_check_value() {
        // "123456789" => 0xF4 for CRC-8/SMBUS.
        assert_eq!(CRC8.compute(b"123456789"), 0xF4);
    }

    // CRC-16/CCITT-FALSE: poly 0x1021, init 0xFFFF.
    const CRC16: Crc = Crc::new(CrcParams::msb(16, 0x1021, 0xFFFF, 0x0000));

    #[test]
    fn crc16_ccitt_false_check_value() {
        assert_eq!(CRC16.compute(b"123456789"), 0x29B1);
    }

    #[test]
    fn bit_api_matches_byte_api() {
        let data = [0b1011_0011u8, 0b0100_1001];
        let a = CRC16.compute(&data);
        let b = CRC16.compute_bits(&data, 16);
        assert_eq!(a, b);
    }

    #[test]
    fn append_and_check() {
        let mut buf = [0u8; 8];
        crate::bits::set_u32(&mut buf, 0, 16, 0xBEEF);
        CRC16.append_bits(&mut buf, 16);
        assert!(CRC16.check_bits(&buf, 16));
        let bit = crate::bits::get(&buf, 3);
        crate::bits::set(&mut buf, 3, !bit);
        assert!(!CRC16.check_bits(&buf, 16));
    }

    #[test]
    fn reflected_crc_matches_reference() {
        // CRC-8/ROHC: poly 0x07, init 0xFF, refin/refout true, xorout 0.
        let p = CrcParams {
            width: 8,
            poly: 0x07,
            init: 0xFF,
            refin: true,
            refout: true,
            xorout: 0x00,
        };
        let c = Crc::new(p);
        // Reference check value for CRC-8/ROHC over "123456789" is 0xD0.
        assert_eq!(c.compute(b"123456789"), 0xD0);
    }
}
