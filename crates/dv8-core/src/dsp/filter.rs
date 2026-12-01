//! Streaming, decimating FIR used as the receive matched filter.

use std::collections::VecDeque;

/// A centred FIR that consumes samples at the input rate and emits one sample
/// every `decim` inputs.
///
/// The filter is zero-padded on the left, so output `n` is centred on input
/// sample `n * decim` and the group delay is compensated by construction. The
/// internal history is pruned as outputs are produced, which keeps memory flat
/// during hours-long reception.
pub struct DecimatingFilter {
    taps: Vec<f32>,
    half: usize,
    decim: usize,
    buf: VecDeque<f32>,
    /// Absolute index of `buf.front()`.
    start: u64,
    /// Index of the next output sample to produce.
    next_out: u64,
}

impl DecimatingFilter {
    /// Create a filter. `taps` must be centred (odd length). `sps_in` and
    /// `sps_out` define the integer decimation factor.
    pub fn new(taps: Vec<f32>, sps_in: usize, sps_out: usize) -> Self {
        assert!(!taps.is_empty());
        assert_eq!(taps.len() % 2, 1, "taps must have an odd, centred length");
        assert!(sps_in >= sps_out);
        assert_eq!(
            sps_in % sps_out,
            0,
            "non-integer decimation is not supported"
        );
        let half = taps.len() / 2;
        Self {
            taps,
            half,
            decim: sps_in / sps_out,
            buf: VecDeque::with_capacity(4096),
            start: 0,
            next_out: 0,
        }
    }

    /// Input-rate decimation factor.
    pub fn decim(&self) -> usize {
        self.decim
    }

    /// Number of taps.
    pub fn len(&self) -> usize {
        self.taps.len()
    }

    /// True when the filter has no taps (never, by construction).
    pub fn is_empty(&self) -> bool {
        self.taps.is_empty()
    }

    /// Reset the filter history while keeping coefficients.
    pub fn reset(&mut self) {
        self.buf.clear();
        self.start = 0;
        self.next_out = 0;
    }

    /// Push input samples, appending every output that becomes available.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.buf.extend(input.iter().copied());
        let taps = &self.taps;
        loop {
            let center = self.next_out.saturating_mul(self.decim as u64);
            let needed_right = center + self.half as u64;
            let available_end = self.start + self.buf.len() as u64;
            if available_end <= needed_right {
                break;
            }
            let base = center as i64 - self.half as i64;
            let mut acc = 0.0f32;
            // Tap `j` multiplies input at absolute index `base + j`.
            for (j, &tap) in taps.iter().enumerate() {
                let idx = base + j as i64;
                if idx < 0 {
                    continue;
                }
                let idx = idx as u64;
                if idx < self.start {
                    continue;
                }
                let rel = (idx - self.start) as usize;
                if rel >= self.buf.len() {
                    break;
                }
                acc += tap * self.buf[rel];
            }
            out.push(acc);
            self.next_out += 1;

            let keep_from = center.saturating_sub(self.half as u64);
            let drop = (keep_from - self.start) as usize;
            if drop > 0 {
                let drop = drop.min(self.buf.len());
                self.buf.drain(..drop);
                self.start += drop as u64;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_passes_through_at_correct_delay() {
        // Identity-ish filter: a single nonzero tap at the centre.
        let mut taps = vec![0.0f32; 5];
        taps[2] = 1.0;
        let mut f = DecimatingFilter::new(taps, 2, 1);
        let mut out = Vec::new();
        let mut input = vec![0.0f32; 20];
        input[6] = 1.0;
        f.process(&input, &mut out);
        // Output n is centred on input 2n, so the impulse at input 6 must show
        // up at output 3.
        assert_eq!(out.len(), 9);
        assert!((out[3] - 1.0).abs() < 1e-6, "{out:?}");
    }

    #[test]
    fn output_count_matches_ratio() {
        let h = crate::dsp::rrc::taps(0.2, 10, 6);
        let mut f = DecimatingFilter::new(h, 10, 2);
        let mut out = Vec::new();
        f.process(&vec![0.0f32; 1000], &mut out);
        // 1000 inputs at decim 5, with a centred 121-tap filter: the last
        // 60 inputs' worth of outputs stays pending until more data arrives.
        assert_eq!(out.len(), 188);
    }

    #[test]
    fn streaming_matches_oneshot() {
        let h = crate::dsp::rrc::taps(0.2, 10, 6);
        let input: Vec<f32> = (0..2000)
            .map(|i| ((i as f32) * 0.01).sin() + 0.3 * ((i as f32) * 0.13).cos())
            .collect();
        let mut a = DecimatingFilter::new(h.clone(), 10, 2);
        let mut out_a = Vec::new();
        a.process(&input, &mut out_a);

        let mut b = DecimatingFilter::new(h, 10, 2);
        let mut out_b = Vec::new();
        for chunk in input.chunks(37) {
            b.process(chunk, &mut out_b);
        }
        assert_eq!(out_a.len(), out_b.len());
        for (i, (x, y)) in out_a.iter().zip(out_b.iter()).enumerate() {
            assert!((x - y).abs() < 1e-5, "sample {i}: {x} vs {y}");
        }
    }
}
