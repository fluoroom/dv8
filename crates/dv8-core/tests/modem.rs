//! End-to-end loopback tests for the shared modem blocks.
//!
//! These are the regression net for the engine: symbols are shaped at 48 kHz,
//! impaired with a fractional timing offset, DC, gain and noise, then pushed
//! through the receive front end and sliced. Any change to the filter, timing
//! loop or resampler that hurts real-world reception will show up here.

use dv8_core::dsp::{rrc, shaper::StreamShaper, RxFrontEnd};

/// Deterministic xorshift noise source so failures are reproducible.
struct Rng(u64);

impl Rng {
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 32) as u32
    }

    fn uniform(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    fn gaussian(&mut self) -> f32 {
        // Irwin-Hall approximation, plenty for noise tests.
        let mut s = 0.0;
        for _ in 0..6 {
            s += self.uniform();
        }
        s * 0.7071
    }
}

fn shape(symbols: &[f32], beta: f32, sps: usize) -> Vec<f32> {
    let taps = rrc::taps(beta, sps, 8);
    let mut s = StreamShaper::new(taps, sps);
    s.push_slice(symbols);
    // Flush the pulse tail.
    for _ in 0..8 {
        s.push(0.0);
    }
    let mut out = vec![0.0f32; (symbols.len() + 8) * sps];
    let n = s.pull(&mut out);
    out.truncate(n);
    out
}

/// Resample with a fractional delay using cubic interpolation.
fn fractional_delay(x: &[f32], delay: f32) -> Vec<f32> {
    if delay.abs() < 1e-6 {
        return x.to_vec();
    }
    let mut y = Vec::with_capacity(x.len());
    let len = x.len() as i64;
    for i in 0..len {
        let p = i as f32 - delay;
        let i0 = p.floor() as i64;
        let t = p - i0 as f32;
        let g = |k: i64| -> f32 {
            if k < 0 || k >= len {
                0.0
            } else {
                x[k as usize]
            }
        };
        let (y0, y1, y2, y3) = (g(i0 - 1), g(i0), g(i0 + 1), g(i0 + 2));
        let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
        let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c = -0.5 * y0 + 0.5 * y2;
        y.push(((a * t + b) * t + c) * t + y1);
    }
    y
}

fn demod(samples: &[f32], sps_in: usize, beta: f32) -> Vec<f32> {
    let taps = rrc::taps(beta, sps_in, 8);
    let mut fe = RxFrontEnd::new(taps, sps_in);
    let mut syms = Vec::new();
    for chunk in samples.chunks(480) {
        fe.process(chunk, &mut syms);
    }
    syms
}

fn symbols_from_indices(indices: &[u8]) -> Vec<f32> {
    indices
        .iter()
        .map(|&d| match d {
            0 => 1.0,
            1 => 1.0 / 3.0,
            2 => -1.0 / 3.0,
            _ => -1.0,
        })
        .collect()
}

fn slice_indices(syms: &[f32]) -> Vec<u8> {
    // Robust amplitude estimate: half the 4FSK symbols sit at the outer level,
    // so the 75th percentile of |y| is the outer deviation even when the stream
    // contains stretches of squelched noise.
    let mut mags: Vec<f32> = syms.iter().map(|x| x.abs()).collect();
    mags.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let outer = mags
        .get(mags.len() * 3 / 4)
        .copied()
        .unwrap_or(1e-6)
        .max(1e-6);
    syms.iter()
        .map(|&y| {
            let n = y / outer;
            if n > 2.0 / 3.0 {
                0
            } else if n > 0.0 {
                1
            } else if n > -2.0 / 3.0 {
                2
            } else {
                3
            }
        })
        .collect()
}

/// Find the integer alignment that maximises agreement between TX and RX
/// symbol indexes. The receiver may lead (it drops the first symbol while the
/// timing loop acquires) or lag, so both directions are searched.
fn best_alignment(tx: &[u8], rx: &[u8]) -> (i32, f32) {
    let mut best = (0i32, 0.0f32);
    // Skip the acquisition transient: the first ~40 symbols are dominated by
    // the DC blocker and timing loop settling. Real receivers acquire on the
    // frame sync word, which lives inside the burst.
    let skip = 40usize;
    for offset in -800i32..=800 {
        let (t0, r0) = if offset >= 0 {
            (0usize, offset as usize)
        } else {
            ((-offset) as usize, 0usize)
        };
        if r0 >= rx.len() || t0 >= tx.len() {
            continue;
        }
        let n = (rx.len() - r0).min(tx.len() - t0);
        if n < 100 + skip {
            continue;
        }
        let hits = (skip..n).filter(|&i| tx[t0 + i] == rx[r0 + i]).count();
        let score = hits as f32 / (n - skip) as f32;
        if score > best.1 {
            best = (offset, score);
        }
    }
    best
}

fn run_loopback(beta: f32, sps: usize, snr_db: f32, delay: f32, seed: u64) -> f32 {
    let mut rng = Rng(seed);
    let n = 2000;
    let tx_idx: Vec<u8> = (0..n).map(|_| (rng.next_u32() % 4) as u8).collect();
    let symbols = symbols_from_indices(&tx_idx);
    let tx = shape(&symbols, beta, sps);
    let tx = fractional_delay(&tx, delay);

    let signal_power = 5.0 / 9.0; // mean square of the four levels
    let noise_sigma = (signal_power / 10f32.powf(snr_db / 10.0)).sqrt();
    let mut impaired = Vec::with_capacity(tx.len() + 5000);
    // Real receivers see continuous audio: the radio's DC offset and the
    // sound card noise are already present during the silence before a burst,
    // which lets the DC blocker settle. Model that with 100 ms of lead-in.
    for _ in 0..4800 {
        impaired.push(0.35 + noise_sigma * rng.gaussian());
    }
    for &x in &tx {
        impaired.push(0.35 + 0.8 * x + noise_sigma * rng.gaussian());
    }

    let rx = demod(&impaired, sps, beta);
    let rx_idx = slice_indices(&rx);
    let (offset, score) = best_alignment(&tx_idx, &rx_idx);
    if std::env::var("DV8_DEBUG").is_ok() {
        eprintln!(
            "delay {delay} snr {snr_db} rx_len {} offset {offset} score {score}",
            rx.len()
        );
        eprintln!("tx {:?}", &tx_idx[..20]);
        eprintln!("rx {:?}", &rx_idx[..20]);
        eprintln!(
            "rx abs mean {}",
            rx.iter().map(|x| x.abs()).sum::<f32>() / rx.len() as f32
        );
        let mut shown = 0;
        for i in 0..tx_idx.len() {
            let r = i as i32 + offset;
            if r < 0 || r as usize >= rx_idx.len() {
                continue;
            }
            if tx_idx[i] != rx_idx[r as usize] && shown < 8 {
                let k = r as usize;
                eprintln!(
                    "  mismatch tx[{i}]={} rx={} y={:+.3} prev={:+.3} next={:+.3}",
                    tx_idx[i],
                    rx_idx[k],
                    rx[k],
                    if k > 0 { rx[k - 1] } else { 0.0 },
                    if k + 1 < rx.len() { rx[k + 1] } else { 0.0 }
                );
                shown += 1;
            }
        }
        for seg in 0..4 {
            let a = seg * 500;
            let b = a + 500;
            let (mut hits, mut tot) = (0, 0);
            for i in a..b {
                let r = i as i32 + offset;
                if r >= 0 && (r as usize) < rx_idx.len() {
                    tot += 1;
                    if tx_idx[i] == rx_idx[r as usize] {
                        hits += 1;
                    }
                }
            }
            eprintln!(
                "  seg {seg}: {:.4} (n={tot})",
                hits as f32 / tot.max(1) as f32
            );
        }
    }
    assert!(
        rx.len() > n / 2,
        "too few symbols: {} (offset {offset})",
        rx.len()
    );
    score
}

#[test]
fn dmr_4fsk_loopback_high_snr() {
    let score = run_loopback(0.2, 10, 25.0, 0.37, 0x1234_5678);
    assert!(score > 0.995, "symbol accuracy {score}");
}

#[test]
fn dmr_4fsk_loopback_negative_delay() {
    let score = run_loopback(0.2, 10, 25.0, -0.41, 0xdead_beef);
    assert!(score > 0.995, "symbol accuracy {score}");
}

#[test]
fn dmr_4fsk_loopback_moderate_snr() {
    let score = run_loopback(0.2, 10, 14.0, 0.22, 0x0bad_f00d);
    assert!(score > 0.97, "symbol accuracy {score}");
}

#[test]
fn m17_4fsk_loopback() {
    let score = run_loopback(0.5, 10, 25.0, 0.31, 0xfeed_face);
    assert!(score > 0.995, "symbol accuracy {score}");
}
