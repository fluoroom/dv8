//! DMR constants.

/// DMR symbol rate.
pub const SYMBOL_RATE: u32 = 4800;
/// Samples per symbol at the 48 kHz engine rate.
pub const SPS: usize = 10;
/// Bits in one burst (27.5 ms).
pub const BURST_BITS: usize = 264;
/// Symbols in one burst.
pub const BURST_SYMBOLS: usize = 132;
/// Samples in one burst.
pub const BURST_SAMPLES: usize = BURST_SYMBOLS * SPS;
/// Samples in one 30 ms slot.
pub const SLOT_SAMPLES: usize = 1440;
/// Samples in one 60 ms frame (two slots).
pub const FRAME_SAMPLES: usize = 2880;

/// Base station voice sync.
pub const SYNC_BS_VOICE: u64 = 0x755F_D7DF_75F7;
/// Base station data sync.
pub const SYNC_BS_DATA: u64 = 0xDFF5_7D75_DF5D;
/// Mobile station voice sync.
pub const SYNC_MS_VOICE: u64 = 0x7F7D_5DD5_7DFD;
/// Mobile station data sync.
pub const SYNC_MS_DATA: u64 = 0xD5D7_F77F_D757;

/// Dibit to symbol level: `dibit -> [+1, +3, -1, -3]`.
pub const DIBIT_TO_SYMBOL: [f32; 4] = [1.0, 3.0, -1.0, -3.0];

/// Canonical AMBE+2 silence codeword (72-bit on-air form).
pub const SILENCE_AMBE: [u8; 9] = [0xB9, 0xE8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2A, 0x6B];

/// Sync pattern kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncKind {
    /// Voice burst sync.
    Voice,
    /// Data/control burst sync.
    Data,
}

impl SyncKind {
    /// The other kind (voice and data syncs are symbol-wise complements).
    pub const fn complement(self) -> Self {
        match self {
            Self::Voice => Self::Data,
            Self::Data => Self::Voice,
        }
    }
}

/// One of the four main sync patterns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncPattern {
    /// 48-bit pattern.
    pub word: u64,
    /// Voice or data family.
    pub kind: SyncKind,
    /// True for base station sourced patterns.
    pub base_station: bool,
}

/// The four patterns used for normal DMR operation.
pub const SYNC_PATTERNS: [SyncPattern; 4] = [
    SyncPattern {
        word: SYNC_BS_VOICE,
        kind: SyncKind::Voice,
        base_station: true,
    },
    SyncPattern {
        word: SYNC_BS_DATA,
        kind: SyncKind::Data,
        base_station: true,
    },
    SyncPattern {
        word: SYNC_MS_VOICE,
        kind: SyncKind::Voice,
        base_station: false,
    },
    SyncPattern {
        word: SYNC_MS_DATA,
        kind: SyncKind::Data,
        base_station: false,
    },
];

/// Convert a 48-bit sync word into 24 expected symbol levels (+-1, +-3).
pub fn sync_symbols(word: u64) -> [f32; 24] {
    let mut out = [0.0f32; 24];
    for (i, slot) in out.iter_mut().enumerate() {
        let shift = 46 - 2 * i;
        let dibit = ((word >> shift) & 0x3) as usize;
        *slot = DIBIT_TO_SYMBOL[dibit];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_symbol_levels() {
        // 0x755FD7DF75F7 begins 01 11 01 01 ... -> +3 -3 +3 +3 ...
        let s = sync_symbols(SYNC_BS_VOICE);
        assert_eq!(s[0], 3.0);
        assert_eq!(s[1], -3.0);
        assert_eq!(s[2], 3.0);
        assert_eq!(s[3], 3.0);
    }

    #[test]
    fn complements_are_negations() {
        // Voice and data sync differ by flipping the MSB of every dibit, which
        // negates the symbol level.
        let v = sync_symbols(SYNC_BS_VOICE);
        let d = sync_symbols(SYNC_BS_DATA);
        for i in 0..24 {
            assert_eq!(v[i], -d[i], "symbol {i}");
        }
    }
}
