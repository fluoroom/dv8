//! YSF/C4FM constants.

/// Frame sync bytes.
pub const SYNC_BYTES: [u8; 5] = [0xD4, 0x71, 0xC9, 0x63, 0x4D];
/// Frame length in bytes (100 ms).
pub const FRAME_BYTES: usize = 120;
/// Frame length in bits.
pub const FRAME_BITS: usize = FRAME_BYTES * 8;
/// Frame length in symbols (2 bits each).
pub const FRAME_SYMBOLS: usize = FRAME_BITS / 2;
/// Samples per symbol at 48 kHz.
pub const SPS: usize = 10;
/// Samples in one 100 ms frame.
pub const FRAME_SAMPLES: usize = FRAME_SYMBOLS * SPS;
/// Sync length in bytes.
pub const SYNC_BYTES_LEN: usize = 5;
/// Sync length in symbols.
pub const SYNC_SYMBOLS: usize = 20;
/// FICH length in bytes.
pub const FICH_BYTES: usize = 25;
/// FICH length in bits.
pub const FICH_BITS: usize = 200;
/// Payload length in bytes.
pub const PAYLOAD_BYTES: usize = 90;
/// Payload length in bits.
pub const PAYLOAD_BITS: usize = 720;
/// Payload length in symbols.
pub const PAYLOAD_SYMBOLS: usize = 360;

/// Preamble byte (MMDVM `YSF_START_SYNC`).
pub const PREAMBLE_BYTE: u8 = 0x77;
/// Preamble length in bytes (200 ms at 9600 bps).
pub const PREAMBLE_BYTES: usize = 240;

/// Dibit to symbol level: `00 -> -1`, `01 -> -3`, `10 -> +1`, `11 -> +3`.
pub const DIBIT_TO_SYMBOL: [f32; 4] = [-1.0, -3.0, 1.0, 3.0];

/// Canonical AMBE+2 2450 silence codeword (72 bits on air).
pub const SILENCE_AMBE: [u8; 9] = [0xB9, 0xE8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2A, 0x6B];

/// CSD whitening sequence (20 bytes).
pub const WHITENING: [u8; 20] = [
    0x93, 0xD7, 0x51, 0x21, 0x9C, 0x2F, 0x6C, 0xD0, 0xEF, 0x0F, 0xF8, 0x3D, 0xF1, 0x73, 0x20, 0x94,
    0xED, 0x1E, 0x7C, 0xD8,
];

/// FICH frame information: header.
pub const FI_HEADER: u8 = 0;
/// FICH frame information: communications.
pub const FI_COMMUNICATIONS: u8 = 1;
/// FICH frame information: terminator.
pub const FI_TERMINATOR: u8 = 2;
/// FICH data type: V/D Mode 1.
pub const DT_VD_MODE1: u8 = 0;
/// FICH communication mode: group 1.
pub const CM_GROUP1: u8 = 0;
/// FICH communication mode: individual.
pub const CM_INDIVIDUAL: u8 = 3;
/// FICH mode: not busy.
pub const MR_NOT_BUSY: u8 = 1;
/// FICH mode: busy.
pub const MR_BUSY: u8 = 2;
/// Callsign field length in CSD.
pub const CALLSIGN_LEN: usize = 10;

/// Generate the 20 sync symbol levels from the sync bytes.
pub fn sync_symbols() -> [f32; SYNC_SYMBOLS] {
    let mut out = [0.0f32; SYNC_SYMBOLS];
    for (i, slot) in out.iter_mut().enumerate() {
        let byte = SYNC_BYTES[i / 4];
        let shift = 6 - 2 * (i % 4);
        let dibit = ((byte >> shift) & 3) as usize;
        *slot = DIBIT_TO_SYMBOL[dibit];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_levels_match_mmdvm() {
        // MMDVM's YSF_SYNC_SYMBOLS_VALUES is the negation of the on-air TX
        // levels because its correlator uses the opposite discriminator
        // convention. Our transmitter produces this sequence for D471C9634D.
        let s = sync_symbols();
        assert_eq!(
            s,
            [
                3.0, -3.0, -3.0, -1.0, -3.0, 3.0, -1.0, -3.0, 3.0, -1.0, 1.0, -3.0, -3.0, 1.0,
                -1.0, 3.0, -3.0, -1.0, 3.0, -3.0
            ]
        );
    }
}
