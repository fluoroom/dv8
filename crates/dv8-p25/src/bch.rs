//! BCH(63,16) used by the P25 NID.

const G: [u8; 48] = [
    1, 1, 0, 0, 1, 1, 0, 1, 1, 0, 0, 1, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 1, 1, 1, 1, 0, 1, 1, 1, 0, 1,
    0, 0, 1, 1, 1, 0, 1, 1, 0, 0, 1, 0, 1, 0, 1, 1,
];

/// Encode a 64-bit NID: 16 info bits (NAC + DUID) and the BCH parity.
/// `parity` sets the final bit (1 for LDU1/LDU2, 0 for HDU/TDU/TSDU/PDU).
pub fn nid_bytes(nac: u16, duid: u8, parity: bool) -> [u8; 8] {
    let info = ((nac & 0x0FFF) << 4) | u16::from(duid & 0x0F);
    let mut data = [0u8; 16];
    for (i, d) in data.iter_mut().enumerate() {
        *d = ((info >> (15 - i)) & 1) as u8;
    }
    let mut bb = [0u8; 47];
    for i in (0..16).rev() {
        let feedback = data[i] ^ bb[46];
        if feedback != 0 {
            for j in (1..47).rev() {
                bb[j] = bb[j - 1] ^ (feedback & G[j]);
            }
            bb[0] = feedback & G[0];
        } else {
            for j in (1..47).rev() {
                bb[j] = bb[j - 1];
            }
            bb[0] = 0;
        }
    }
    let mut bits = [0u8; 64];
    bits[..16].copy_from_slice(&data);
    bits[16..63].copy_from_slice(&bb);
    bits[63] = u8::from(parity);
    let mut out = [0u8; 8];
    for (i, &b) in bits.iter().enumerate() {
        if b != 0 {
            out[i >> 3] |= 0x80 >> (i & 7);
        }
    }
    out
}

/// Extract the NAC and DUID from the systematic first 16 bits of a NID.
pub fn nid_info(nid: &[u8; 8]) -> (u16, u8) {
    let info = (u16::from(nid[0]) << 8) | u16::from(nid[1]);
    ((info >> 4) & 0x0FFF, (info & 0x0F) as u8)
}

/// Check the BCH parity of a received 64-bit NID (ignoring the final parity
/// bit, which is a separate even-parity bit and not part of the BCH word).
pub fn nid_parity_ok(nid: &[u8; 8]) -> bool {
    let (nac, duid) = nid_info(nid);
    let parity = (nid[7] & 1) != 0;
    let check = nid_bytes(nac, duid, parity);
    let mut diff = 0u32;
    for i in 0..8 {
        diff += u32::from((nid[i] ^ check[i]).count_ones());
    }
    diff <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_nid() {
        assert_eq!(
            nid_bytes(0x293, 0x05, true),
            [0x29, 0x35, 0x55, 0xEF, 0x2C, 0x65, 0x34, 0x37]
        );
        assert_eq!(nid_info(&nid_bytes(0x293, 0x0A, true)), (0x293, 0x0A));
    }
}
