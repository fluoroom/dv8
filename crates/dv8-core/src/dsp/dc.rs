//! One-pole DC blocker for discriminator audio.
//!
//! Radio discriminator outputs usually carry a DC offset that would bias every
//! 4FSK decision. The blocker also removes sub-audio rumble below the data
//! band without touching the 4.8 kHz symbol spectrum.

/// One-pole high-pass filter with a configurable corner frequency.
pub struct DcBlocker {
    avg: f32,
    alpha: f32,
}

impl DcBlocker {
    /// Create a blocker with corner frequency `cutoff_hz` at `sample_rate`.
    pub fn new(cutoff_hz: f32, sample_rate: f32) -> Self {
        let alpha = 1.0 - (-2.0 * std::f32::consts::PI * cutoff_hz / sample_rate).exp();
        Self {
            // Starting from zero (rather than the first input sample) matters
            // for burst modes: priming to the first sample would drag the
            // average to the burst's leading edge and inject a DC step for the
            // whole 20-60 ms transmission. Starting at zero lets the first
            // milliseconds through untouched while the average catches up.
            avg: 0.0,
            alpha: alpha.clamp(1e-6, 0.5),
        }
    }

    /// Filter one sample.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.avg += self.alpha * (x - self.avg);
        x - self.avg
    }

    /// Reset the internal average.
    pub fn reset(&mut self) {
        self.avg = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_constant_offset() {
        let mut d = DcBlocker::new(20.0, 48_000.0);
        let mut y = 0.0;
        for _ in 0..48_000 {
            y = d.process(0.5);
        }
        assert!(y.abs() < 1e-3, "residual {y}");
    }

    #[test]
    fn passes_symbol_rate_content() {
        let mut d = DcBlocker::new(20.0, 48_000.0);
        let mut peak = 0.0f32;
        for i in 0..4_800 {
            let x = (2.0 * std::f32::consts::PI * 1_200.0 * i as f32 / 48_000.0).sin();
            let y = d.process(x);
            peak = peak.max(y.abs());
        }
        assert!(peak > 0.95, "peak {peak}");
    }
}
