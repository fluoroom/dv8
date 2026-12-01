//! Symbol timing recovery for real-valued FSK/PAM baseband.
//!
//! The engine receives discriminator audio at two samples per symbol (after
//! matched filtering and decimation). An eye-peak detector drives a second
//! order loop whose output is a continuous fractional resampling position;
//! symbols are produced by cubic interpolation at that position.
//!
//! The detector compares |y| a little before and after the current instant.
//! Matched-filtered FSK has maximum eye opening at the symbol centre, so the
//! loop climbs the magnitude peak. Unlike Gardner this has no stable lock at
//! the half-symbol point, which matters on short bursts that start at an
//! arbitrary phase: a half-symbol lock silently halves the useful eye and
//! roughly doubles the error rate.

use std::collections::VecDeque;

/// Second-order Gardner timing recovery at two samples per symbol.
pub struct TimingRecovery {
    /// Absolute input index (in two-sample-per-symbol units) of the next symbol.
    pos: f64,
    hist: VecDeque<f32>,
    start: u64,
    started: bool,
    integrator: f32,
    kp: f32,
    ki: f32,
    power: f32,
    /// Average magnitude of the timing error detector output, 0..1 region.
    pub error_avg: f32,
    /// Lock quality 0..1 derived from the TED variance.
    pub lock: f32,
    /// Symbols produced so far.
    pub symbols: u64,
}

impl TimingRecovery {
    /// `kp`/`ki` are the proportional and integral loop gains. Reasonable
    /// defaults for 4800 sym/s at high SNR are `kp = 0.03`, `ki = 0.0002`.
    /// The integral term is deliberately weak and tightly clamped: sound card
    /// clock error is measured in ppm, and a wide integrator winds up on the
    /// burst ramps that dominate these links.
    pub fn new(kp: f32, ki: f32) -> Self {
        Self {
            pos: 2.0,
            hist: VecDeque::with_capacity(1024),
            start: 0,
            started: false,
            integrator: 0.0,
            kp,
            ki,
            power: 1e-3,
            error_avg: 1.0,
            lock: 0.0,
            symbols: 0,
        }
    }

    /// Set loop gains at runtime (used for wideband acquisition).
    pub fn set_gains(&mut self, kp: f32, ki: f32) {
        self.kp = kp;
        self.ki = ki;
    }

    /// Reset the loop, clearing history.
    pub fn reset(&mut self) {
        self.pos = 2.0;
        self.hist.clear();
        self.start = 0;
        self.started = false;
        self.integrator = 0.0;
        self.power = 1e-3;
        self.error_avg = 1.0;
        self.lock = 0.0;
        self.symbols = 0;
    }

    /// Feed 2-sps samples and append recovered symbols.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        for &x in input {
            self.push(x);
            while self.can_emit() {
                out.push(self.emit());
            }
        }
    }

    #[inline]
    fn push(&mut self, x: f32) {
        self.hist.push_back(x);
        // ~5 ms time constant at 9600 Hz. A slow (100 ms) estimate leaves the
        // loop gain wrong for a whole 27.5 ms DMR burst, so it never locks.
        self.power = 0.98 * self.power + 0.02 * x * x;
        if !self.started {
            if self.hist.len() >= 8 {
                self.pos = self.start as f64 + 2.5;
                self.started = true;
                // Drop the samples before the first symbol we will emit.
                let keep = (self.pos.floor() as u64).saturating_sub(3);
                self.prune(keep);
            }
            return;
        }
        // Loop body is driven from process() so it can drain everything.
    }

    #[inline]
    fn can_emit(&self) -> bool {
        if !self.started {
            return false;
        }
        let end = self.start + self.hist.len() as u64;
        (self.pos.floor() as u64) + 2 < end
    }

    #[inline]
    fn emit(&mut self) -> f32 {
        let y = self.interp(self.pos);
        // Eye-peak detector: probe a tenth of a symbol either side of the
        // current instant. If the later probe has more magnitude we are early
        // and should advance the sampling position faster.
        let early = self.interp(self.pos - 0.2);
        let late = self.interp(self.pos + 0.2);
        let e_raw = late.abs() - early.abs();
        // Normalise by the signal amplitude so loop gain does not depend on
        // the radio's output level.
        let e = (e_raw * 3.0 / (self.power.sqrt() + 1e-6)).clamp(-1.5, 1.5);

        self.integrator = (self.integrator + self.ki * e).clamp(-0.02, 0.02);
        let correction = (self.kp * e + self.integrator).clamp(-0.45, 0.45);
        self.pos += 2.0 + correction as f64;

        self.symbols += 1;

        self.error_avg = 0.995 * self.error_avg + 0.005 * e.abs();
        let quality = 1.0 - (self.error_avg * 2.0).clamp(0.0, 1.0);
        self.lock = 0.98 * self.lock + 0.02 * quality;

        let keep = (self.pos - 3.0).floor().max(0.0) as u64;
        self.prune(keep);
        y
    }

    #[inline]
    fn prune(&mut self, keep_from: u64) {
        if keep_from <= self.start {
            return;
        }
        let drop = ((keep_from - self.start) as usize).min(self.hist.len().saturating_sub(4));
        if drop > 0 {
            self.hist.drain(..drop);
            self.start += drop as u64;
        }
    }

    #[inline]
    fn get(&self, idx: i64) -> f32 {
        if idx < 0 {
            return 0.0;
        }
        let idx = idx as u64;
        if idx < self.start {
            return 0.0;
        }
        let rel = idx - self.start;
        if rel >= self.hist.len() as u64 {
            return 0.0;
        }
        self.hist[rel as usize]
    }

    /// Catmull-Rom cubic interpolation at a fractional absolute index.
    #[inline]
    fn interp(&self, p: f64) -> f32 {
        let i = p.floor();
        let t = (p - i) as f32;
        let i = i as i64;
        let y0 = self.get(i - 1);
        let y1 = self.get(i);
        let y2 = self.get(i + 1);
        let y3 = self.get(i + 2);
        let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
        let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c = -0.5 * y0 + 0.5 * y2;
        ((a * t + b) * t + c) * t + y1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_about_one_symbol_per_two_inputs() {
        // 2-sps RRC-shaped 4FSK; check the loop produces the right rate.
        let taps = crate::dsp::rrc::taps(0.2, 10, 6);
        let mut sh = crate::dsp::shaper::StreamShaper::new(taps, 10);
        for i in 0..400 {
            sh.push(if i % 3 == 0 { 1.0 } else { -1.0 / 3.0 });
        }
        for _ in 0..8 {
            sh.push(0.0);
        }
        let mut audio = vec![0.0f32; 4000];
        let n = sh.pull(&mut audio);
        audio.truncate(n);

        // Feed the 48 kHz audio through a decimating filter to 2 sps first.
        let taps = crate::dsp::rrc::taps(0.2, 10, 6);
        let mut f = crate::dsp::filter::DecimatingFilter::new(taps, 10, 2);
        let mut two = Vec::new();
        f.process(&audio, &mut two);

        let mut tr = TimingRecovery::new(0.03, 0.0002);
        let mut syms = Vec::new();
        tr.process(&two, &mut syms);
        assert!(syms.len() > 380, "only {} symbols", syms.len());
        assert!(syms.len() < 430, "too many symbols: {}", syms.len());
    }

    #[test]
    fn interpolation_is_exact_at_integers() {
        let mut tr = TimingRecovery::new(0.05, 0.001);
        for (i, x) in [0.0f32, 0.5, 1.0, -0.5, 2.0].iter().enumerate() {
            tr.hist.push_back(*x);
            let _ = i;
        }
        for i in 0..5 {
            let v = tr.interp(i as f64);
            assert!((v - tr.hist[i]).abs() < 1e-5);
        }
    }
}
