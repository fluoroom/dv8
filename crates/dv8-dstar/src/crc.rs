//! CRC-16/X-25 used by the D-STAR header.

/// Compute CRC-16/X-25 (reflected CCITT, init and xorout 0xFFFF).
pub fn x25(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &b in data {
        crc ^= b as u16;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0x8408;
            } else {
                crc >>= 1;
            }
        }
    }
    crc ^ 0xFFFF
}

/// Verify a header-style buffer whose last two bytes hold the CRC little-endian.
pub fn check(data: &[u8]) -> bool {
    if data.len() < 3 {
        return false;
    }
    let n = data.len();
    let stored = u16::from_le_bytes([data[n - 2], data[n - 1]]);
    x25(&data[..n - 2]) == stored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_value() {
        // CRC-16/X-25 check value for "123456789" is 0x906E.
        assert_eq!(x25(b"123456789"), 0x906E);
    }

    #[test]
    fn golden_header_crc() {
        // MMDVM calibration header: 39 bytes then A9 6A.
        let mut h = [0u8; 41];
        h[3..11].copy_from_slice(b"DIRECT  ");
        h[11..19].copy_from_slice(b"DIRECT  ");
        h[19..27].copy_from_slice(b"CQCQCQ  ");
        h[27..35].copy_from_slice(b"MMDVM   ");
        h[35..39].copy_from_slice(b"TEST");
        assert_eq!(x25(&h[..39]), 0x6AA9);
        h[39] = 0xA9;
        h[40] = 0x6A;
        assert!(check(&h));
    }
}
