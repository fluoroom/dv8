//! Gaussian pulse shaping for GMSK (D-STAR).
//!
//! GMSK is MSK with the frequency pulse filtered by a Gaussian low-pass. The
//! discriminator output of a GMSK carrier is therefore the bit stream smoothed
//! by that Gaussian, which is what these taps model in both directions of the
//! link.

use crate::math::{normalize_symbol_gain, PI};

/// Design a Gaussian frequency pulse.
///
/// * `bt`   — bandwidth-time product, 0.5 for D-STAR.
/// * `sps`  — samples per symbol.
/// * `span` — half-length in symbols.
pub fn taps(bt: f32, sps: usize, span: usize) -> Vec<f32> {
    assert!(sps > 0);
    assert!(span > 0);
    let bt = bt.clamp(0.05, 2.0);
    // alpha = sqrt(ln 2 / 2) / BT, in symbol periods.
    let alpha = (std::f32::consts::LN_2 / 2.0).sqrt() / bt;
    let len = 2 * span * sps + 1;
    let center = (len - 1) as f32 / 2.0;
    let mut h = Vec::with_capacity(len);
    for i in 0..len {
        let t = (i as f32 - center) / sps as f32;
        let v = ((2.0 * PI).sqrt() / alpha) * (-(2.0 * PI * PI * t * t) / (alpha * alpha)).exp();
        h.push(v);
    }
    // Unit phase gain: a constant bit stream produces a constant deviation
    // of the same amplitude. (The receive side rescales for matched filtering.)
    normalize_symbol_gain(&mut h, sps);
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_are_positive_and_symmetric() {
        let h = taps(0.5, 10, 5);
        for (i, &v) in h.iter().enumerate() {
            assert!(v >= 0.0);
            assert!((v - h[h.len() - 1 - i]).abs() < 1e-5);
        }
    }

    #[test]
    fn symbol_gain_is_one() {
        let h = taps(0.5, 10, 5);
        let center = h.len() / 2;
        let sum: f32 = (0..h.len())
            .filter(|i| (*i as i64 - center as i64) % 10 == 0)
            .map(|i| h[i])
            .sum();
        assert!((sum - 1.0).abs() < 1e-4, "symbol gain {sum}");
    }
}
