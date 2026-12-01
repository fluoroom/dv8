//! CCITT-16 CRC as used by the YSF FICH and CSD channels.
//!
//! MMDVM's `addCCITT162` starts with a zero register, uses polynomial 0x1021,
//! complements the result, and stores it big-endian in the last two bytes.
//! This is not CRC-16/X.25 (init 0xFFFF) and not CRC-16/XMODEM (no final
//! complement); using the wrong variant makes every FICH unusable.

/// Compute the CCITT-16 register (init 0, MSB-first, no final XOR).
pub fn ccitt16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            if crc & 0x8000 != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Append the CRC to a buffer, overwriting its last two bytes.
pub fn add(buf: &mut [u8]) {
    let n = buf.len();
    assert!(n > 2);
    let crc = !ccitt16(&buf[..n - 2]);
    buf[n - 2] = (crc >> 8) as u8;
    buf[n - 1] = crc as u8;
}

/// Verify the CRC stored in the last two bytes.
pub fn check(buf: &[u8]) -> bool {
    let n = buf.len();
    if n < 3 {
        return false;
    }
    let crc = !ccitt16(&buf[..n - 2]);
    buf[n - 2] == (crc >> 8) as u8 && buf[n - 1] == crc as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_and_check() {
        let mut b = [0u8; 6];
        b[..4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
        add(&mut b);
        assert!(check(&b));
        b[0] ^= 1;
        assert!(!check(&b));
    }
}
