//! Digital signal processing blocks shared by every dv8 mode.

pub mod dc;
pub mod filter;
pub mod gaussian;
pub mod rrc;
pub mod shaper;
pub mod timing;

pub use dc::DcBlocker;
pub use filter::DecimatingFilter;
pub use shaper::StreamShaper;
pub use timing::TimingRecovery;

/// Complete receive front end for discriminator audio.
///
/// Chains DC blocking, matched filtering with decimation to two samples per
/// symbol, and Gardner timing recovery. The output is a stream of soft symbols
/// at the symbol rate; amplitude is *not* normalised, so modes own their level
/// tracking (this keeps the front end mode independent and avoids AGC pumping
/// on bursty signals).
pub struct RxFrontEnd {
    dc: DcBlocker,
    filter: DecimatingFilter,
    timing: TimingRecovery,
    blocked: Vec<f32>,
    decimated: Vec<f32>,
}

impl RxFrontEnd {
    /// `taps` must be designed for `sps_in` samples per symbol; the output is
    /// produced at two samples per symbol.
    pub fn new(taps_in: Vec<f32>, sps_in: usize) -> Self {
        // The transmit-side taps are normalised so that one *phase* sums to
        // one (unit symbol gain when interpolating). A receive filter running
        // at the input rate must approximate the continuous-time matched
        // filter integral, so it needs the 1/sps sample-interval factor.
        let scale = 1.0 / sps_in as f32;
        let taps: Vec<f32> = taps_in.iter().map(|t| t * scale).collect();
        Self {
            dc: DcBlocker::new(20.0, crate::SAMPLE_RATE as f32),
            filter: DecimatingFilter::new(taps, sps_in, 2),
            timing: TimingRecovery::new(0.03, 0.0002),
            blocked: Vec::with_capacity(8192),
            decimated: Vec::with_capacity(4096),
        }
    }

    /// Replace the timing loop gains (e.g. wideband acquisition).
    pub fn set_timing_gains(&mut self, kp: f32, ki: f32) {
        self.timing.set_gains(kp, ki);
    }

    /// Timing loop lock quality, 0..1.
    pub fn timing_lock(&self) -> f32 {
        self.timing.lock
    }

    /// Symbols recovered so far.
    pub fn symbols(&self) -> u64 {
        self.timing.symbols
    }

    /// Drop all history.
    pub fn reset(&mut self) {
        self.dc.reset();
        self.filter.reset();
        self.timing.reset();
        self.blocked.clear();
        self.decimated.clear();
    }

    /// Feed 48 kHz discriminator audio, appending recovered soft symbols.
    pub fn process(&mut self, input: &[f32], symbols: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        self.blocked.clear();
        self.blocked.reserve(input.len());
        for &x in input {
            self.blocked.push(self.dc.process(x));
        }
        self.decimated.clear();
        self.filter.process(&self.blocked, &mut self.decimated);
        self.timing.process(&self.decimated, symbols);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontend_produces_symbols_from_tone_burst() {
        // A 2400 Hz tone at 48 kHz looks like alternating symbols at 4800 baud;
        // the front end must produce roughly one symbol per 10 input samples.
        let n = 48_000;
        let mut input = Vec::with_capacity(n);
        for i in 0..n {
            input.push((2.0 * std::f32::consts::PI * 2400.0 * i as f32 / 48_000.0).sin());
        }
        let taps = rrc::taps(0.35, 10, 6);
        let mut fe = RxFrontEnd::new(taps, 10);
        let mut syms = Vec::new();
        for chunk in input.chunks(480) {
            fe.process(chunk, &mut syms);
        }
        // 1 s at 4800 sym/s, minus filter/sync latency.
        assert!(syms.len() > 4700, "got {}", syms.len());
    }
}
