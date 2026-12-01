//! Hamming(10,6,3) used for the P25 link-control fields.

/// Encode one 6-bit symbol in place to 10 bits (`d[0..6]` in, `d[0..10]` out).
pub fn encode_1063(d: &mut [u8; 10]) {
    d[6] = d[0] ^ d[1] ^ d[2] ^ d[5];
    d[7] = d[0] ^ d[1] ^ d[3] ^ d[5];
    d[8] = d[0] ^ d[2] ^ d[3] ^ d[4];
    d[9] = d[1] ^ d[2] ^ d[3] ^ d[4];
}

/// Correct one bit of a received 10-bit Hamming word. Returns whether a bit
/// was changed.
pub fn decode_1063(d: &mut [u8; 10]) -> bool {
    let c0 = d[0] ^ d[1] ^ d[2] ^ d[5];
    let c1 = d[0] ^ d[1] ^ d[3] ^ d[5];
    let c2 = d[0] ^ d[2] ^ d[3] ^ d[4];
    let c3 = d[1] ^ d[2] ^ d[3] ^ d[4];
    let n = u8::from(c0 != d[6])
        | (u8::from(c1 != d[7]) << 1)
        | (u8::from(c2 != d[8]) << 2)
        | (u8::from(c3 != d[9]) << 3);
    let fix = match n {
        0x01 => Some(6),
        0x02 => Some(7),
        0x04 => Some(8),
        0x08 => Some(9),
        0x07 => Some(0),
        0x0B => Some(1),
        0x0D => Some(2),
        0x0E => Some(3),
        0x0C => Some(4),
        0x03 => Some(5),
        _ => None,
    };
    if let Some(i) = fix {
        d[i] ^= 1;
        true
    } else {
        false
    }
}

/// Encode 3 bytes (24 bits) into 4 Hamming codewords, packed as 5 bytes.
pub fn encode_chunk(data: &[u8; 3]) -> [u8; 5] {
    let bits = super::consts::bytes_to_bits(data);
    let mut out = [0u8; 5];
    let mut n = 0usize;
    for g in 0..4 {
        let mut h = [0u8; 10];
        h[..6].copy_from_slice(&bits[g * 6..g * 6 + 6]);
        encode_1063(&mut h);
        for &b in &h {
            if b != 0 {
                out[n >> 3] |= 0x80 >> (n & 7);
            }
            n += 1;
        }
    }
    out
}

/// Decode a 5-byte Hamming field back to 3 bytes.
pub fn decode_chunk(data: &[u8; 5]) -> [u8; 3] {
    let bits = super::consts::bytes_to_bits(data);
    let mut out = [0u8; 24];
    for g in 0..4 {
        let mut h = [0u8; 10];
        h.copy_from_slice(&bits[g * 10..g * 10 + 10]);
        decode_1063(&mut h);
        out[g * 6..g * 6 + 6].copy_from_slice(&h[..6]);
    }
    let mut bytes = [0u8; 3];
    for (i, &b) in out.iter().enumerate() {
        if b != 0 {
            bytes[i >> 3] |= 0x80 >> (i & 7);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_correction() {
        let data = [0xA5, 0x3C, 0x77];
        let enc = encode_chunk(&data);
        assert_eq!(decode_chunk(&enc), data);
        let mut bad = enc;
        bad[2] ^= 0x04;
        assert_eq!(decode_chunk(&bad), data);
    }
}
