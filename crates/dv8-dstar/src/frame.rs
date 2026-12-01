//! D-STAR voice frames and slow data.

use crate::bytes_to_bits;
use crate::consts::*;

/// Build one 12-byte DV frame from an AMBE codeword and slow data.
pub fn voice_frame(voice: &[u8; 9], slow: &[u8; 3]) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[..9].copy_from_slice(voice);
    out[9..].copy_from_slice(slow);
    out
}

/// Split a 12-byte frame into voice and slow data.
pub fn split_frame(frame: &[u8; 12]) -> ([u8; 9], [u8; 3]) {
    let mut voice = [0u8; 9];
    voice.copy_from_slice(&frame[..9]);
    let mut slow = [0u8; 3];
    slow.copy_from_slice(&frame[9..]);
    (voice, slow)
}

/// Slow-data filler for frames 1..20 of a superframe (`0x66` scrambled).
pub fn filler_slow() -> [u8; 3] {
    let mut out = [0u8; 3];
    for i in 0..3 {
        out[i] = 0x66 ^ SLOW_SCRAMBLE[i];
    }
    out
}

/// Scramble/descramble one slow-data chunk.
pub fn scramble_slow(chunk: &[u8; 3]) -> [u8; 3] {
    [
        chunk[0] ^ SLOW_SCRAMBLE[0],
        chunk[1] ^ SLOW_SCRAMBLE[1],
        chunk[2] ^ SLOW_SCRAMBLE[2],
    ]
}

/// True when this is the frame-0 slow-data sync.
pub fn is_data_sync(slow: &[u8; 3]) -> bool {
    *slow == DATA_SYNC_BYTES
}

/// Bits for one 12-byte frame, on-air order (LSB-first).
pub fn frame_bits(frame: &[u8; 12]) -> Vec<u8> {
    bytes_to_bits(frame)
}

/// End-of-transmission on-air bytes: the six-byte pattern three times.
pub fn eot_bytes() -> Vec<u8> {
    let mut out = Vec::with_capacity(18);
    for _ in 0..3 {
        out.extend_from_slice(&EOT_BYTES);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filler_matches_golden() {
        assert_eq!(filler_slow(), [0x16, 0x29, 0xF5]);
    }

    #[test]
    fn text_frame_slow_scramble() {
        // CalDStarTX first text frame: 'M','M' -> 30 02 DE.
        let slow = [0x40, b'M', b'M'];
        assert_eq!(scramble_slow(&slow), [0x30, 0x02, 0xDE]);
    }

    #[test]
    fn eot_pattern() {
        let eot = eot_bytes();
        assert_eq!(eot.len(), 18);
        assert_eq!(&eot[..6], &EOT_BYTES);
    }
}
