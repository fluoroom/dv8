//! Burst assembly and parsing.
//!
//! Voice burst: `[108 payload bits][48 sync][108 payload bits]` containing
//! three 72-bit vocoder codewords.
//! Data burst: `[98 BPTC][10 SLOT][48 sync][10 SLOT][98 BPTC]`.

use crate::consts::*;
use crate::lc::{Lc, MASK_TERMINATOR, MASK_VOICE_LC};
use crate::{bits_to_bytes, bits_u32, bytes_to_bits, golay, u64_bits};

/// A decoded data burst.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataBurst {
    /// Colour code.
    pub color_code: u8,
    /// Data type (1 = voice LC header, 2 = terminator, ...).
    pub data_type: u8,
    /// Decoded link control, when the data type carries one.
    pub lc: Option<Lc>,
}

/// Build a voice burst from three 72-bit vocoder codewords.
pub fn voice_burst(vf: &[[u8; 9]; 3], sync: u64) -> [u8; 33] {
    let mut bits = Vec::with_capacity(BURST_BITS);
    for frame in vf {
        bits.extend(bytes_to_bits(frame));
    }
    debug_assert_eq!(bits.len(), 216);
    let mut out = Vec::with_capacity(BURST_BITS);
    out.extend_from_slice(&bits[..108]);
    out.extend(u64_bits(sync, 48));
    out.extend_from_slice(&bits[108..]);
    let packed = bits_to_bytes(&out);
    let mut burst = [0u8; 33];
    burst.copy_from_slice(&packed);
    burst
}

/// Parse a voice burst into three 72-bit vocoder codewords.
pub fn decode_voice(burst: &[u8; 33]) -> [[u8; 9]; 3] {
    let bits = bytes_to_bits(burst);
    let mut payload = Vec::with_capacity(216);
    payload.extend_from_slice(&bits[..108]);
    payload.extend_from_slice(&bits[156..264]);
    let packed = bits_to_bytes(&payload);
    let mut out = [[0u8; 9]; 3];
    out[0].copy_from_slice(&packed[..9]);
    out[1].copy_from_slice(&packed[9..18]);
    out[2].copy_from_slice(&packed[18..27]);
    out
}

/// Build a data burst carrying a full LC.
pub fn data_burst(lc_bits: &[u8], color_code: u8, data_type: u8, sync: u64) -> [u8; 33] {
    debug_assert_eq!(lc_bits.len(), 96);
    let bptc = crate::bptc::encode(lc_bits);
    let slot = golay::encode(((color_code & 0xF) << 4) | (data_type & 0xF));
    let slot_bits = u64_bits(slot as u64, 20);

    let mut out = Vec::with_capacity(BURST_BITS);
    out.extend_from_slice(&bptc[..98]);
    out.extend_from_slice(&slot_bits[..10]);
    out.extend(u64_bits(sync, 48));
    out.extend_from_slice(&slot_bits[10..]);
    out.extend_from_slice(&bptc[98..]);
    let packed = bits_to_bytes(&out);
    let mut burst = [0u8; 33];
    burst.copy_from_slice(&packed);
    burst
}

/// Decode a data burst; returns `None` if the SLOT or BPTC/RS check fails.
pub fn decode_data(burst: &[u8; 33]) -> Option<DataBurst> {
    let bits = bytes_to_bits(burst);
    let mut bptc = Vec::with_capacity(196);
    bptc.extend_from_slice(&bits[..98]);
    bptc.extend_from_slice(&bits[166..264]);
    let mut slot_bits = Vec::with_capacity(20);
    slot_bits.extend_from_slice(&bits[98..108]);
    slot_bits.extend_from_slice(&bits[156..166]);
    let slot_word = bits_u32(&slot_bits, 0, 20);
    let slot = golay::decode(slot_word)?;
    let color_code = (slot >> 4) as u8;
    let data_type = (slot & 0xF) as u8;

    let info = crate::bptc::decode(&bptc)?;
    let cw_bytes = bits_to_bytes(&info);
    let mut cw = [0u8; 12];
    cw.copy_from_slice(&cw_bytes[..12]);
    let mask = match data_type {
        1 => MASK_VOICE_LC,
        2 => MASK_TERMINATOR,
        _ => 0,
    };
    let lc = if matches!(data_type, 1 | 2) {
        Lc::from_codeword(&cw, mask)
    } else {
        None
    };
    Some(DataBurst {
        color_code,
        data_type,
        lc,
    })
}

/// Convenience: build a voice LC header burst with the subscriber sync.
pub fn voice_lc_header(lc: &Lc, color_code: u8) -> [u8; 33] {
    data_burst(&lc.to_bits(MASK_VOICE_LC), color_code, 1, SYNC_MS_DATA)
}

/// Convenience: build a terminator burst with the subscriber sync.
pub fn terminator(lc: &Lc, color_code: u8) -> [u8; 33] {
    data_burst(&lc.to_bits(MASK_TERMINATOR), color_code, 2, SYNC_MS_DATA)
}

/// Convenience: build a voice burst with the subscriber sync.
pub fn subscriber_voice(vf: &[[u8; 9]; 3]) -> [u8; 33] {
    voice_burst(vf, SYNC_MS_VOICE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(burst: &[u8; 33]) -> String {
        burst.iter().map(|b| format!("{b:02X}")).collect()
    }

    #[test]
    fn golden_idle_burst() {
        let info = [
            0xFF, 0x83, 0xDF, 0x17, 0x32, 0x09, 0x4E, 0xD1, 0xE7, 0xCD, 0x8A, 0x91,
        ];
        let burst = data_burst(&bytes_to_bits(&info), 0, 9, SYNC_BS_DATA);
        assert_eq!(
            hex(&burst),
            "53C25EABA8671DC7383BD936025DFF57D75DF5D4B7F6E465171B48CA6D4FC610B4"
        );
        let decoded = decode_data(&burst).unwrap();
        assert_eq!(decoded.color_code, 0);
        assert_eq!(decoded.data_type, 9);
    }

    #[test]
    fn golden_terminator_burst() {
        // An empty terminator LC: all-zero 72 bits, masked.
        let lc = Lc::default();
        let burst = data_burst(&lc.to_bits(MASK_TERMINATOR), 1, 2, SYNC_BS_DATA);
        assert_eq!(
            hex(&burst),
            "00CC01800194014808B0088004ADFF57D75DF5D96590017800D0084014000D8015"
        );
        let decoded = decode_data(&burst).unwrap();
        assert_eq!(decoded.color_code, 1);
        assert_eq!(decoded.data_type, 2);
        assert_eq!(decoded.lc, Some(Lc::default()));
    }

    #[test]
    fn golden_voice_lc_header() {
        let lc = Lc::group_voice(0x000001, 0x000002);
        let burst = data_burst(&lc.to_bits(MASK_VOICE_LC), 1, 1, SYNC_BS_DATA);
        assert_eq!(
            hex(&burst),
            "0010015E028812380E304440046DFF57D75DF5DE322C0328019007A005410D0055"
        );
        let decoded = decode_data(&burst).unwrap();
        assert_eq!(decoded.color_code, 1);
        assert_eq!(decoded.data_type, 1);
        assert_eq!(decoded.lc, Some(lc));
    }

    #[test]
    fn voice_roundtrip() {
        let vf = [[0x11; 9], [0x22; 9], [0x33; 9]];
        let burst = subscriber_voice(&vf);
        assert_eq!(decode_voice(&burst), vf);
    }
}
