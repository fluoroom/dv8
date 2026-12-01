//! M17 constants from the 2.1.1 air interface.

/// LSF frame sync word (`55F7`).
pub const SYNC_LSF: u16 = 0x55F7;
/// Stream frame sync word (`FF5D`).
pub const SYNC_STREAM: u16 = 0xFF5D;
/// Packet frame sync word (`75FF`).
pub const SYNC_PACKET: u16 = 0x75FF;
/// BERT frame sync word (`DF55`).
pub const SYNC_BERT: u16 = 0xDF55;
/// End-of-transmission symbol pattern (`555D`, repeated 24 times).
pub const SYNC_EOT: u16 = 0x555D;

/// Fixed 46-byte payload randomizer (applied after interleaving).
pub const RANDOMIZER: [u8; 46] = [
    0xD6, 0xB5, 0xE2, 0x30, 0x82, 0xFF, 0x84, 0x62, 0xBA, 0x4E, 0x96, 0x90, 0xD8, 0x98, 0xDD, 0x5D,
    0x0C, 0xC8, 0x52, 0x43, 0x91, 0x1D, 0xF8, 0x6E, 0x68, 0x2F, 0x35, 0xDA, 0x14, 0xEA, 0xCD, 0x76,
    0x19, 0x8D, 0xD5, 0x80, 0xD1, 0x33, 0x87, 0x13, 0x57, 0x18, 0x2D, 0x29, 0x78, 0xC3,
];

/// Golay(24,12) parity row masks, indexed by data bit 0 (MSB) .. 11 (LSB).
pub const GOLAY_MASKS: [u16; 12] = [
    0xC75, 0x63B, 0xF68, 0x7B4, 0x3DA, 0xD99, 0x6CD, 0x367, 0xDC6, 0xA97, 0x93E, 0x8EB,
];

/// Base-40 callsign alphabet (space, A-Z, 0-9, dash, slash, dot).
pub const ALPHABET: &[u8; 40] = b" ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-/.";

/// Sync symbol patterns, normalised to +-1, in the order they appear on air.
pub const SYNC_LSF_SYMBOLS: [f32; 8] = [1.0, 1.0, 1.0, 1.0, -1.0, -1.0, 1.0, -1.0];
/// Stream sync symbols.
pub const SYNC_STREAM_SYMBOLS: [f32; 8] = [-1.0, -1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
/// Packet sync symbols.
pub const SYNC_PACKET_SYMBOLS: [f32; 8] = [1.0, -1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0];
/// BERT sync symbols.
pub const SYNC_BERT_SYMBOLS: [f32; 8] = [-1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0, 1.0];

/// Dibit to symbol level: `dibit -> [+1, +3, -1, -3]`.
pub const DIBIT_TO_SYMBOL: [f32; 4] = [1.0, 3.0, -1.0, -3.0];

/// Frame duration in milliseconds.
pub const FRAME_MS: u64 = 40;
/// Preamble length in symbols (192 = one frame).
pub const PREAMBLE_SYMBOLS: usize = 192;
/// EoT length in symbols (192 = one frame, 24 repetitions of 8).
pub const EOT_SYMBOLS: usize = 192;

/// Number of symbols in one M17 frame (8 sync + 184 payload).
pub const FRAME_SYMBOLS: usize = 192;
/// Number of payload bits in one M17 frame.
pub const FRAME_BITS: usize = 368;
/// Number of payload symbols in one M17 frame.
pub const PAYLOAD_SYMBOLS: usize = 184;
/// Samples per symbol at the 48 kHz engine rate.
pub const SPS: usize = 10;
/// Samples in one 40 ms M17 frame.
pub const FRAME_SAMPLES: usize = FRAME_SYMBOLS * SPS;
