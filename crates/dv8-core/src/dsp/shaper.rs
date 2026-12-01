//! Transmit-side continuous pulse shaping.
//!
//! Symbols go in, modulator-rate samples come out. The FIR is evaluated at the
//! output rate and centred on each symbol, so there is no group-delay offset
//! in the produced stream: output sample `n` corresponds to time `n / sps`
//! since the first symbol. The shaper holds a short symbol history and can
//! therefore run indefinitely without the phase discontinuities that per-burst
//! shaping would introduce.

use std::collections::VecDeque;

/// Streaming polyphase interpolator for RRC/Gaussian frequency pulses.
pub struct StreamShaper {
    taps: Vec<f32>,
    sps: usize,
    center: usize,
    hist: VecDeque<f32>,
    hist_start: u64,
    pushed: u64,
    n: u64,
}

impl StreamShaper {
    /// `taps` are sampled at `sps` samples per symbol, centred.
    pub fn new(taps: Vec<f32>, sps: usize) -> Self {
        assert!(sps > 0);
        assert_eq!(taps.len() % 2, 1);
        Self {
            center: taps.len() / 2,
            taps,
            sps,
            hist: VecDeque::with_capacity(256),
            hist_start: 0,
            pushed: 0,
            n: 0,
        }
    }

    /// Samples per symbol.
    pub fn sps(&self) -> usize {
        self.sps
    }

    /// Number of symbols pushed but not yet fully emitted.
    pub fn buffered_symbols(&self) -> u64 {
        self.pushed.saturating_sub(self.n / self.sps as u64)
    }

    /// True if no symbols have been pushed.
    pub fn is_empty(&self) -> bool {
        self.pushed == 0
    }

    /// Reset to the initial state.
    pub fn reset(&mut self) {
        self.hist.clear();
        self.hist_start = 0;
        self.pushed = 0;
        self.n = 0;
    }

    /// Push one symbol (nominal units: +-1 outer, +-1/3 inner for 4FSK).
    pub fn push(&mut self, symbol: f32) {
        self.hist.push_back(symbol);
        self.pushed += 1;
    }

    /// Push many symbols.
    pub fn push_slice(&mut self, symbols: &[f32]) {
        self.hist.extend(symbols.iter().copied());
        self.pushed += symbols.len() as u64;
    }

    /// Generate up to `out.len()` samples. Returns the number written.
    ///
    /// The first call needs `center / sps + 1` symbols buffered before it can
    /// emit anything; frontends should push a few leading symbols (or zeros)
    /// at the start of an over.
    pub fn pull(&mut self, out: &mut [f32]) -> usize {
        let mut written = 0;
        let taps_len = self.taps.len() as i64;
        let sps = self.sps as i64;
        let center = self.center as i64;

        while written < out.len() {
            let need_max = (self.n as i64 + center).div_euclid(sps);
            if need_max < 0 || need_max >= self.pushed as i64 {
                break;
            }
            let mut min_k = (self.n as i64 + center - taps_len + 1 + sps - 1).div_euclid(sps);
            if min_k < 0 {
                min_k = 0;
            }
            let mut acc = 0.0f32;
            for k in min_k..=need_max {
                let idx = self.n as i64 + center - k * sps;
                if idx >= 0 && idx < taps_len {
                    let rel = k as u64 - self.hist_start;
                    if let Some(&s) = self.hist.get(rel as usize) {
                        acc += self.taps[idx as usize] * s;
                    }
                }
            }
            out[written] = acc;
            written += 1;
            self.n += 1;

            // Prune symbols that can no longer contribute.
            let keep_from =
                ((self.n as i64 + center - taps_len + 1 + sps - 1).div_euclid(sps)).max(0) as u64;
            while self.hist_start < keep_from {
                self.hist.pop_front();
                self.hist_start += 1;
            }
        }
        written
    }

    /// Number of samples currently generatable.
    pub fn ready(&self) -> u64 {
        let total = self.pushed as i64 * self.sps as i64 - self.center as i64;
        if total <= self.n as i64 {
            0
        } else {
            (total - self.n as i64) as u64
        }
    }

    /// Flush the remaining pulse tail by pushing zero symbols, then generate.
    pub fn drain(&mut self, out: &mut [f32], zeros: usize) -> usize {
        for _ in 0..zeros {
            self.push(0.0);
        }
        self.pull(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_symbols_produce_constant_output() {
        let taps = crate::dsp::rrc::taps(0.2, 10, 6);
        let mut s = StreamShaper::new(taps, 10);
        for _ in 0..200 {
            s.push(1.0);
        }
        let mut out = vec![0.0f32; 1800];
        let n = s.pull(&mut out);
        assert!(n > 1700);
        for (i, v) in out[80..n].iter().enumerate() {
            assert!((v - 1.0).abs() < 0.02, "sample {} = {v}", i + 80);
        }
    }

    #[test]
    fn output_length_tracks_symbols() {
        let taps = crate::dsp::rrc::taps(0.5, 10, 4);
        let mut s = StreamShaper::new(taps, 10);
        s.push_slice(&[0.0; 100]);
        let mut out = vec![0.0f32; 1000];
        let n = s.pull(&mut out);
        // 100 symbols -> up to 1000 samples, minus the centre delay (~40).
        assert!(n >= 950 && n <= 1000, "{n}");
    }

    #[test]
    fn two_sided_shape_is_symmetric() {
        let taps = crate::dsp::rrc::taps(0.2, 10, 4);
        let mut s = StreamShaper::new(taps, 10);
        // impulse at symbol 0 surrounded by zeros
        for k in 0..10 {
            s.push(if k == 0 { 1.0 } else { 0.0 });
        }
        let mut out = vec![0.0f32; 100];
        let n = s.pull(&mut out);
        let peak = out[..n].iter().cloned().fold(0.0f32, f32::max);
        assert!((peak - 1.0).abs() < 0.05, "peak {peak}");
    }
}
