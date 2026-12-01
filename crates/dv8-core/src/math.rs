//! Small math helpers used by the DSP and FEC layers.
//!
//! Everything here is deliberately `f32` and branch-predictable; the hot
//! per-sample paths use only multiply/accumulate and never call these.

/// π as `f32`.
pub const PI: f32 = std::f32::consts::PI;

/// 2π as `f32`.
pub const TAU: f32 = std::f32::consts::TAU;

/// `sinc(t) = sin(πt)/(πt)`, with `sinc(0) = 1`.
pub fn sinc(t: f32) -> f32 {
    if t.abs() < 1e-8 {
        1.0
    } else {
        let x = PI * t;
        x.sin() / x
    }
}

/// Normalise an impulse response so that the sum over symbol-spaced taps is
/// one. This preserves the symbol amplitude for a constant symbol stream while
/// removing the arbitrary scaling of the analytical filter formula.
pub fn normalize_symbol_gain(taps: &mut [f32], sps: usize) {
    let center = taps.len() / 2;
    let mut sum = 0.0f32;
    let mut i = center % sps;
    while i < taps.len() {
        sum += taps[i];
        i += sps;
    }
    if sum.abs() > 1e-9 {
        let k = 1.0 / sum;
        for t in taps.iter_mut() {
            *t *= k;
        }
    }
}

/// Normalise an impulse response to unit DC gain (area one).
pub fn normalize_dc_gain(taps: &mut [f32]) {
    let sum: f32 = taps.iter().sum();
    if sum.abs() > 1e-9 {
        let k = 1.0 / sum;
        for t in taps.iter_mut() {
            *t *= k;
        }
    }
}

/// Fast `1/sqrt(x)` approximation, good to ~1e-3 relative error, used only by
/// non-critical meter code.
pub fn inv_sqrt(x: f32) -> f32 {
    if x <= 0.0 {
        0.0
    } else {
        1.0 / x.sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sinc_at_zero_is_one() {
        assert_eq!(sinc(0.0), 1.0);
    }

    #[test]
    fn sinc_null_at_integer() {
        for k in 1..8 {
            assert!(sinc(k as f32).abs() < 1e-6, "sinc({k})");
        }
    }

    #[test]
    fn symbol_gain_normalisation_preserves_dc() {
        let mut taps = vec![0.1f32; 41];
        normalize_symbol_gain(&mut taps, 10);
        let center = 20;
        let mut sum = 0.0;
        let mut i = center % 10;
        while i < taps.len() {
            sum += taps[i];
            i += 10;
        }
        assert!((sum - 1.0).abs() < 1e-5);
    }
}
