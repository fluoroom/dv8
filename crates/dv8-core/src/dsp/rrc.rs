//! Root-raised-cosine pulse shaping and matched filtering.
//!
//! The RRC pulse is used both as the transmit shaping pulse and as the receive
//! matched filter for DMR and M17 (4FSK). Because the input of the engine is
//! the radio's discriminator output, the "pulse" here is a *frequency* pulse:
//! the waveform the radio modulates onto the carrier is exactly the filtered
//! symbol stream.

use crate::math::{normalize_symbol_gain, PI};

/// Design a root-raised-cosine FIR.
///
/// * `beta` — roll-off factor, `0 < beta <= 1` (0.2 for DMR, 0.5 for M17).
/// * `sps`  — samples per symbol at the sampling rate the filter will run at.
/// * `span` — filter half-length in symbols (total length is `2*span*sps + 1`).
///
/// The result is normalised so that the sum of the taps at symbol-spaced
/// offsets is one; a constant symbol stream therefore comes out at the symbol
/// amplitude, which keeps the deviation calibration meaningful.
pub fn taps(beta: f32, sps: usize, span: usize) -> Vec<f32> {
    assert!(sps > 0, "sps must be positive");
    assert!(span > 0, "span must be positive");
    let beta = beta.clamp(0.01, 1.0);
    let len = 2 * span * sps + 1;
    let center = (len - 1) as f32 / 2.0;
    let mut h = Vec::with_capacity(len);
    for i in 0..len {
        let t = (i as f32 - center) / sps as f32;
        h.push(impulse(t, beta));
    }
    normalize_symbol_gain(&mut h, sps);
    h
}

/// RRC impulse response at time `t` measured in symbol periods.
fn impulse(t: f32, beta: f32) -> f32 {
    if t.abs() < 1e-6 {
        return 1.0 - beta + 4.0 * beta / PI;
    }
    let den = 1.0 - (4.0 * beta * t).powi(2);
    if den.abs() < 1e-6 {
        // Removable singularity at t = +-1/(4 beta): take the numerical limit.
        let d = 1e-4;
        return 0.5 * (raw(t - d, beta) + raw(t + d, beta));
    }
    raw(t, beta)
}

#[inline]
fn raw(t: f32, beta: f32) -> f32 {
    let num = (PI * t * (1.0 - beta)).sin() + 4.0 * beta * t * (PI * t * (1.0 + beta)).cos();
    num / (PI * t * (1.0 - (4.0 * beta * t).powi(2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_are_finite_and_symmetric() {
        for beta in [0.2f32, 0.35, 0.5, 1.0] {
            let h = taps(beta, 10, 8);
            assert_eq!(h.len(), 161);
            for (i, &v) in h.iter().enumerate() {
                assert!(v.is_finite(), "tap {i} not finite for beta {beta}");
                assert!((v - h[h.len() - 1 - i]).abs() < 1e-5, "asymmetry at {i}");
            }
        }
    }

    #[test]
    fn unity_symbol_gain() {
        let h = taps(0.2, 10, 8);
        let center = h.len() / 2;
        let total: f32 = h
            .iter()
            .enumerate()
            .filter(|(i, _)| (*i as i64 - center as i64) % 10 == 0)
            .map(|(_, v)| *v)
            .sum();
        assert!((total - 1.0).abs() < 1e-4, "symbol gain {total}");
    }

    #[test]
    fn nyquist_isi_is_small() {
        // Convolving the pulse with itself must yield a raised cosine with
        // zero ISI at symbol instants.
        let h = taps(0.2, 10, 8);
        let n = 2 * h.len() - 1;
        let mut c = vec![0.0f32; n];
        for (i, &a) in h.iter().enumerate() {
            for (j, &b) in h.iter().enumerate() {
                c[i + j] += a * b;
            }
        }
        let center = c.len() / 2;
        for k in 1..7 {
            let idx = center + k * 10;
            if idx < c.len() {
                assert!(c[idx].abs() < 0.02, "ISI at {k}: {}", c[idx]);
            }
        }
    }
}
