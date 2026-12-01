//! D-STAR physical and link constants.

/// Header sync bit-order constant (formed by the preamble, `EA A6` and the
/// zero nibble).
pub const SYNC_HEADER: u32 = 0x00_557650;
/// Header sync bit mask.
pub const SYNC_HEADER_MASK: u32 = 0x00FF_FFFF;

/// Data sync bytes as transmitted (LSB-first): frame 0 of a superframe.
pub const DATA_SYNC_BYTES: [u8; 3] = [0x55, 0x2D, 0x16];
/// Data sync as a bit-order constant.
pub const SYNC_DATA: u32 = 0x00AA_B468;

/// End-of-transmission match, on a sliding 32-bit window.
pub const SYNC_EOT: u32 = 0xAAAA_135E;
/// End-of-transmission bytes, repeated three times.
pub const EOT_BYTES: [u8; 6] = [0x55, 0x55, 0x55, 0x55, 0xC8, 0x7A];

/// Canonical AMBE null frame (silence), 72 bits.
pub const NULL_AMBE: [u8; 9] = [0x9E, 0x8D, 0x32, 0x88, 0x26, 0x1A, 0x3F, 0x61, 0xE8];

/// Slow-data scrambler (24-bit repeating).
pub const SLOW_SCRAMBLE: [u8; 3] = [0x70, 0x4F, 0x93];

/// Preamble byte.
pub const PREAMBLE_BYTE: u8 = 0xAA;
/// Number of preamble bytes transmitted before the header.
pub const PREAMBLE_BYTES: usize = 120;
/// `EA A6` prefix of the header block.
pub const HEADER_PREFIX: [u8; 2] = [0xEA, 0xA6];
/// Header block length (4-bit lead + 660 coded bits).
pub const HEADER_BLOCK_BYTES: usize = 83;
/// Header information length (including CRC).
pub const HEADER_BYTES: usize = 41;

/// Bit to symbol level: logical 0 is positive deviation, 1 negative.
pub const BIT_TO_SYMBOL: [f32; 2] = [1.0, -1.0];
