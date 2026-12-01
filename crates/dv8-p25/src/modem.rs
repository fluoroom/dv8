//! P25 Phase 1 C4FM pulse shaping helpers.

use std::f32::consts::PI;

use crate::consts::{bits_to_symbols, bytes_to_bits, DIBIT_TO_LEVEL};

/// Raised-cosine pulse shaping taps, normalised to unity DC gain.
pub fn rc_taps(alpha: f32, sps: usize, span: usize) -> Vec<f32> {
    let mut h = Vec::with_capacity(2 * span * sps + 1);
    let n = (span * sps) as isize;
    for k in -n..=n {
        let t = k as f32 / sps as f32;
        let sinc = if t.abs() < 1e-9 {
            1.0
        } else {
            (PI * t).sin() / (PI * t)
        };
        let denom = 1.0 - (2.0 * alpha * t).powi(2);
        let v = if denom.abs() < 1e-6 {
            (PI / 4.0) * sinc
        } else {
            sinc * (PI * alpha * t).cos() / denom
        };
        h.push(v);
    }
    let sum: f32 = h.iter().sum();
    if sum.abs() > 1e-12 {
        for v in &mut h {
            *v /= sum;
        }
    }
    h
}

/// P25 sync levels for the 6-byte frame sync.
pub fn sync_symbols() -> Vec<f32> {
    bits_to_symbols(&bytes_to_bits(&crate::consts::SYNC_BYTES))
}

/// Convert packed bytes to P25 symbol levels.
pub fn bytes_to_symbols(data: &[u8]) -> Vec<f32> {
    bits_to_symbols(&bytes_to_bits(data))
}

/// Normalised correlation of a 24-symbol window with the P25 sync.
/// Returns `(abs(score), inverted)`.
pub fn sync_score(window: &[f32]) -> Option<(f32, bool)> {
    if window.len() != 24 {
        return None;
    }
    let expected = sync_symbols();
    let e: f32 = window.iter().map(|v| v * v).sum::<f32>().sqrt();
    let s: f32 = expected.iter().map(|v| v * v).sum::<f32>().sqrt();
    if e < 1e-9 || s < 1e-9 {
        return None;
    }
    let dot: f32 = window.iter().zip(expected.iter()).map(|(a, b)| a * b).sum();
    let score = dot / (e * s);
    Some((score.abs(), score < 0.0))
}

/// Slice 864 symbols into 1728 bits. `amp` is the outer symbol magnitude.
pub fn slice(symbols: &[f32], amp: f32, invert: bool) -> Vec<u8> {
    let amp = amp.max(1e-6);
    let high = 2.0 * amp / 3.0;
    let mut bits = Vec::with_capacity(symbols.len() * 2);
    for &raw in symbols {
        let v = if invert { -raw } else { raw };
        let d = if v > high {
            3u8
        } else if v > 0.0 {
            2
        } else if v > -high {
            0
        } else {
            1
        };
        bits.push((d >> 1) & 1);
        bits.push(d & 1);
    }
    bits
}

/// Map a dibit to its P25 level (for tests/tools).
pub fn dibit_level(d: u8) -> f32 {
    DIBIT_TO_LEVEL[usize::from(d & 3)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc_dc_gain() {
        let h = rc_taps(0.2, 10, 8);
        let sum: f32 = h.iter().sum();
        assert!((sum - 1.0).abs() < 1e-5);
    }

    #[test]
    fn sync_pattern_length() {
        assert_eq!(sync_symbols().len(), 24);
    }
}
