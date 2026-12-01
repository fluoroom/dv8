//! YSF frame assembly, payload chunking and C4FM symbol mapping.

use crate::consts::*;
use crate::fich::Fich;
use crate::{bits_to_bytes, bytes_to_bits};

/// Build a 120-byte frame from a FICH, a 45-byte data block and a 45-byte
/// "voice" block (which carries CSD2 in header frames).
pub fn build_frame(fich: &Fich, data: &[u8; 45], voice: &[u8; 45]) -> [u8; FRAME_BYTES] {
    let mut frame = [0u8; FRAME_BYTES];
    frame[..SYNC_BYTES_LEN].copy_from_slice(&SYNC_BYTES);
    frame[SYNC_BYTES_LEN..SYNC_BYTES_LEN + FICH_BYTES].copy_from_slice(&fich.encode());
    let payload = &mut frame[SYNC_BYTES_LEN + FICH_BYTES..];
    for i in 0..5 {
        payload[18 * i..18 * i + 9].copy_from_slice(&data[9 * i..9 * i + 9]);
        payload[18 * i + 9..18 * i + 18].copy_from_slice(&voice[9 * i..9 * i + 9]);
    }
    frame
}

/// Concatenate five 9-byte AMBE codewords into a 45-byte voice block.
pub fn ambe_block(frames: &[[u8; 9]; 5]) -> [u8; 45] {
    let mut out = [0u8; 45];
    for (i, f) in frames.iter().enumerate() {
        out[9 * i..9 * i + 9].copy_from_slice(f);
    }
    out
}

/// Split a 45-byte voice block into five 9-byte codewords.
pub fn split_ambe(block: &[u8; 45]) -> [[u8; 9]; 5] {
    let mut out = [[0u8; 9]; 5];
    for i in 0..5 {
        out[i].copy_from_slice(&block[9 * i..9 * i + 9]);
    }
    out
}

/// Extract the five data chunks from the 90-byte payload.
pub fn data_block(frame: &[u8; FRAME_BYTES]) -> [u8; 45] {
    let payload = &frame[SYNC_BYTES_LEN + FICH_BYTES..];
    let mut out = [0u8; 45];
    for i in 0..5 {
        out[9 * i..9 * i + 9].copy_from_slice(&payload[18 * i..18 * i + 9]);
    }
    out
}

/// Extract the five voice chunks from the 90-byte payload.
pub fn voice_block(frame: &[u8; FRAME_BYTES]) -> [u8; 45] {
    let payload = &frame[SYNC_BYTES_LEN + FICH_BYTES..];
    let mut out = [0u8; 45];
    for i in 0..5 {
        out[9 * i..9 * i + 9].copy_from_slice(&payload[18 * i + 9..18 * i + 18]);
    }
    out
}

/// Decode the FICH from a 120-byte frame.
pub fn frame_fich(frame: &[u8; FRAME_BYTES]) -> Option<Fich> {
    let mut bytes = [0u8; FICH_BYTES];
    bytes.copy_from_slice(&frame[SYNC_BYTES_LEN..SYNC_BYTES_LEN + FICH_BYTES]);
    Fich::decode(&bytes)
}

/// Convert a 120-byte frame into 480 C4FM symbols.
pub fn frame_symbols(frame: &[u8; FRAME_BYTES]) -> Vec<f32> {
    let bits = bytes_to_bits(frame);
    let mut out = Vec::with_capacity(FRAME_SYMBOLS);
    for i in (0..bits.len()).step_by(2) {
        let dibit = ((bits[i] << 1) | bits[i + 1]) as usize;
        out.push(DIBIT_TO_SYMBOL[dibit]);
    }
    debug_assert_eq!(out.len(), FRAME_SYMBOLS);
    out
}

/// 200 ms preamble: 240 bytes of 0x77.
pub fn preamble_symbols() -> Vec<f32> {
    let bytes = vec![PREAMBLE_BYTE; PREAMBLE_BYTES];
    let bits = bytes_to_bits(&bytes);
    let mut out = Vec::with_capacity(bits.len() / 2);
    for i in (0..bits.len()).step_by(2) {
        let dibit = ((bits[i] << 1) | bits[i + 1]) as usize;
        out.push(DIBIT_TO_SYMBOL[dibit]);
    }
    out
}

/// Slice soft symbols into bits using the C4FM mapping.
///
/// `amp` is the outer deviation; `invert` flips polarity. Returns the bits and
/// the normalised mean-square constellation error.
pub fn symbols_to_bits(symbols: &[f32], amp: f32, invert: bool) -> (Vec<u8>, f32) {
    let amp = amp.max(1e-6);
    let mut bits = Vec::with_capacity(symbols.len() * 2);
    let mut err = 0.0f32;
    for &y0 in symbols {
        let y = if invert { -y0 } else { y0 };
        let n = y / amp;
        let (dibit, nearest) = if n > 2.0 / 3.0 {
            (3u8, 1.0f32)
        } else if n > 0.0 {
            (2u8, 1.0 / 3.0)
        } else if n > -2.0 / 3.0 {
            (0u8, -1.0 / 3.0)
        } else {
            (1u8, -1.0f32)
        };
        let d = n - nearest;
        err += d * d;
        bits.push(dibit >> 1);
        bits.push(dibit & 1);
    }
    (bits, err / symbols.len().max(1) as f32)
}

/// Convert 920 payload bits (200 FICH + 720 payload) into 25+90 bytes.
pub fn split_bits(bits: &[u8]) -> Option<([u8; FICH_BYTES], [u8; PAYLOAD_BYTES])> {
    if bits.len() < FICH_BITS + PAYLOAD_BITS {
        return None;
    }
    let fich = bits_to_bytes(&bits[..FICH_BITS]);
    let payload = bits_to_bytes(&bits[FICH_BITS..FICH_BITS + PAYLOAD_BITS]);
    Some((fich.try_into().ok()?, payload.try_into().ok()?))
}

/// Split a 90-byte payload into its five data and five voice chunks.
pub fn split_payload(payload: &[u8; PAYLOAD_BYTES]) -> ([u8; 45], [u8; 45]) {
    let mut data = [0u8; 45];
    let mut voice = [0u8; 45];
    for i in 0..5 {
        data[9 * i..9 * i + 9].copy_from_slice(&payload[18 * i..18 * i + 9]);
        voice[9 * i..9 * i + 9].copy_from_slice(&payload[18 * i + 9..18 * i + 18]);
    }
    (data, voice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_chunking_roundtrip() {
        let data: [u8; 45] = core::array::from_fn(|i| i as u8);
        let voice: [u8; 45] = core::array::from_fn(|i| 0xA0 + i as u8);
        let f = crate::Fich {
            fi: FI_COMMUNICATIONS,
            mr: MR_NOT_BUSY,
            ..Default::default()
        };
        let frame = build_frame(&f, &data, &voice);
        assert_eq!(data_block(&frame), data);
        assert_eq!(voice_block(&frame), voice);
        assert_eq!(frame_fich(&frame), Some(f));
    }

    #[test]
    fn symbol_roundtrip() {
        let frame: [u8; 120] = core::array::from_fn(|i| (i * 7) as u8);
        let syms = frame_symbols(&frame);
        let (bits, _) = symbols_to_bits(&syms, 3.0, false);
        assert_eq!(bits_to_bytes(&bits), frame.to_vec());
    }
}
