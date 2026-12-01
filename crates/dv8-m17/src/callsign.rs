//! M17 callsign encoding (base-40, little-endian digits).
//!
//! A callsign is nine base-40 digits packed into 48 bits, least significant
//! digit first. Characters outside the alphabet are encoded as spaces.

use dv8_core::Callsign;

use crate::consts::ALPHABET;

/// Encode a callsign into its 48-bit M17 representation.
///
/// The input is upper-cased, truncated to nine characters and space padded.
/// Unknown characters become spaces (the caller should validate first).
pub fn encode(call: &str) -> u64 {
    if call.eq_ignore_ascii_case("@ALL") {
        return 0xFFFF_FFFF_FFFF;
    }
    let mut value = 0u64;
    let mut pow = 1u64;
    for ch in call.chars().take(9) {
        let c = ch.to_ascii_uppercase() as u8;
        let idx = ALPHABET.iter().position(|&a| a == c).unwrap_or(0) as u64;
        value = value.saturating_add(idx.saturating_mul(pow));
        pow = pow.saturating_mul(40);
    }
    value & 0x0000_FFFF_FFFF_FFFF
}

/// Decode a 48-bit M17 callsign.
pub fn decode(mut value: u64) -> Callsign {
    if value == 0xFFFF_FFFF_FFFF {
        return Callsign::new("@ALL").unwrap();
    }
    let mut buf = [0u8; 9];
    for slot in buf.iter_mut() {
        let idx = (value % 40) as usize;
        *slot = ALPHABET[idx];
        value /= 40;
    }
    // Trim trailing padding.
    let mut len = 9;
    while len > 0 && buf[len - 1] == b' ' {
        len -= 1;
    }
    Callsign::from_bytes(&buf[..len])
}

/// True when every character is representable in the M17 alphabet.
pub fn is_valid(call: &str) -> bool {
    !call.is_empty()
        && call.len() <= 9
        && call
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'/' | b'.' | b'@'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_vectors() {
        assert_eq!(encode("N0CALL"), 0x0000_4B13_D106);
        assert_eq!(encode("M17-REF"), 0x0005_DA40_9AED);
        assert_eq!(encode("AB1CD"), 0x0000_009F_DD51);
        assert_eq!(encode("@ALL"), 0xFFFF_FFFF_FFFF);
    }

    #[test]
    fn roundtrip() {
        for s in ["N0CALL", "M17-REF", "AB1CD", "W1AW-7"] {
            let v = encode(s);
            assert_eq!(decode(v).as_str(), s, "value {v:012X}");
        }
    }

    #[test]
    fn validation() {
        assert!(is_valid("N0CALL"));
        assert!(!is_valid("bad!"));
        assert!(!is_valid(""));
        assert!(!is_valid("TOO-LONG-CALL"));
    }
}
