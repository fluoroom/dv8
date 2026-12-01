//! BPTC(196,96): the DMR block product turbo code for call control.

/// Hamming(15,11) generator rows.
const H15: [u16; 11] = [
    0x4009, 0x200D, 0x100F, 0x080E, 0x0407, 0x020A, 0x0105, 0x008B, 0x004C, 0x0026, 0x0013,
];

/// Hamming(13,9) generator rows.
const H13: [u16; 9] = [
    0x100F, 0x080E, 0x0407, 0x020A, 0x0105, 0x008B, 0x004C, 0x0026, 0x0013,
];

fn encode_hamming(data: u16, rows: &[u16]) -> u16 {
    let mut word = 0u16;
    let n = rows.len();
    for (i, &row) in rows.iter().enumerate() {
        if data & (1 << (n - 1 - i)) != 0 {
            word ^= row;
        }
    }
    word
}

/// Correct at most one bit in an `n`-bit Hamming codeword.
fn correct_hamming(word: u16, n: usize, rows: &[u16]) -> Option<u16> {
    let k = rows.len();
    let check = |w: u16| -> bool {
        let data = (w >> (n - k)) & ((1 << k) - 1);
        encode_hamming(data, rows) == w
    };
    if check(word) {
        return Some(word);
    }
    for bit in 0..n {
        let candidate = word ^ (1 << bit);
        if check(candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Encode 96 information bits into the 196-bit transmitted array.
pub fn encode(info: &[u8]) -> Vec<u8> {
    assert!(info.len() >= 96);
    // 13 rows x 15 columns, row-major.
    let mut matrix = [[0u8; 15]; 13];

    // Row 0: three reserved zeros then the first eight information bits.
    let mut row = [0u8; 11];
    row[3..11].copy_from_slice(&info[..8]);
    let code = encode_hamming(bits_to_u16(&row), &H15);
    for c in 0..15 {
        matrix[0][c] = ((code >> (14 - c)) & 1) as u8;
    }
    for r in 1..9 {
        let start = 8 + (r - 1) * 11;
        let mut row = [0u8; 11];
        row.copy_from_slice(&info[start..start + 11]);
        let code = encode_hamming(bits_to_u16(&row), &H15);
        for c in 0..15 {
            matrix[r][c] = ((code >> (14 - c)) & 1) as u8;
        }
    }
    // Column parity: Hamming(13,9) over the nine row bits.
    for c in 0..15 {
        let mut col = [0u8; 9];
        for r in 0..9 {
            col[r] = matrix[r][c];
        }
        let code = encode_hamming(bits_to_u16(&col), &H13);
        for r in 9..13 {
            matrix[r][c] = ((code >> (12 - r)) & 1) as u8;
        }
    }

    // Flatten: index 0 is the lone reserved bit, then the 13x15 matrix.
    let mut flat = [0u8; 196];
    for r in 0..13 {
        for c in 0..15 {
            flat[1 + r * 15 + c] = matrix[r][c];
        }
    }
    // Interleave: transmitted bit q is matrix bit (13*q) mod 196.
    let mut out = vec![0u8; 196];
    for q in 0..196 {
        out[q] = flat[(13 * q) % 196];
    }
    out
}

/// Decode a 196-bit received array into 96 information bits.
pub fn decode(input: &[u8]) -> Option<Vec<u8>> {
    assert!(input.len() >= 196);
    let mut flat = [0u8; 196];
    for m in 0..196 {
        flat[m] = input[(181 * m) % 196];
    }
    let mut matrix = [[0u8; 15]; 13];
    for r in 0..13 {
        for c in 0..15 {
            matrix[r][c] = flat[1 + r * 15 + c];
        }
    }

    // Iterate row and column single-error correction; corrections can help
    // each other, which is why the references loop.
    for _ in 0..5 {
        let mut changed = false;
        for r in 0..9 {
            let mut word = 0u16;
            for c in 0..15 {
                word = (word << 1) | matrix[r][c] as u16;
            }
            match correct_hamming(word, 15, &H15) {
                Some(fixed) if fixed != word => {
                    for c in 0..15 {
                        matrix[r][c] = ((fixed >> (14 - c)) & 1) as u8;
                    }
                    changed = true;
                }
                _ => {}
            }
        }
        for c in 0..15 {
            let mut word = 0u16;
            for r in 0..13 {
                word = (word << 1) | matrix[r][c] as u16;
            }
            match correct_hamming(word, 13, &H13) {
                Some(fixed) if fixed != word => {
                    for r in 0..13 {
                        matrix[r][c] = ((fixed >> (12 - r)) & 1) as u8;
                    }
                    changed = true;
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }

    // Row 0 columns 3..10 then rows 1..8 columns 0..10.
    let mut info = Vec::with_capacity(96);
    for c in 3..11 {
        info.push(matrix[0][c]);
    }
    for r in 1..9 {
        for c in 0..11 {
            info.push(matrix[r][c]);
        }
    }
    Some(info)
}

fn bits_to_u16(bits: &[u8]) -> u16 {
    let mut v = 0u16;
    for &b in bits {
        v = (v << 1) | (b & 1) as u16;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bits_to_bytes, bytes_to_bits};

    #[test]
    fn golden_idle_block() {
        let info = bytes_to_bits(&[
            0xFF, 0x83, 0xDF, 0x17, 0x32, 0x09, 0x4E, 0xD1, 0xE7, 0xCD, 0x8A, 0x91,
        ]);
        let coded = encode(&info);
        assert_eq!(
            bits_to_bytes(&coded),
            [
                0x53, 0xC2, 0x5E, 0xAB, 0xA8, 0x67, 0x1D, 0xC7, 0x38, 0x3B, 0xD9, 0x36, 0x3F, 0x6E,
                0x46, 0x51, 0x71, 0xB4, 0x8C, 0xA6, 0xD4, 0xFC, 0x61, 0x0B, 0x40
            ]
        );
        assert_eq!(decode(&coded).unwrap(), info);
    }

    #[test]
    fn corrects_single_errors() {
        let info = bytes_to_bits(&[
            0x00, 0x10, 0x01, 0x5E, 0x02, 0x88, 0x12, 0x38, 0x0E, 0x30, 0x44, 0x40,
        ]);
        let mut coded = encode(&info);
        for pos in [0usize, 37, 100, 195] {
            coded[pos] ^= 1;
            assert_eq!(decode(&coded).unwrap(), info, "error at {pos}");
            coded[pos] ^= 1;
        }
    }
}
