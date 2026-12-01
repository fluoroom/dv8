//! M17 convolutional code: K=5, rate 1/2, G1=0x19, G2=0x17.
//!
//! Every frame appends four zero tail bits, so the encoder starts and ends in
//! state zero. The decoder is a 16-state Viterbi with hard decisions plus
//! erasure support (used for punctured positions).

/// Number of encoder states.
pub const STATES: usize = 16;
/// Constraint length.
pub const K: usize = 5;
/// Tail bits appended to every frame.
pub const TAIL: usize = 4;

/// Encoder output pair for input bit `b` from state `s`.
#[inline]
fn outputs(s: u8, b: u8) -> (u8, u8) {
    let g1 = b ^ ((s >> 2) & 1) ^ ((s >> 3) & 1);
    let g2 = b ^ (s & 1) ^ ((s >> 1) & 1) ^ ((s >> 3) & 1);
    (g1, g2)
}

/// Convolve `info` bits (MSB-first order as given), appending the four tail
/// bits. Returns `2 * (info.len() + 4)` coded bits.
pub fn encode(info: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity((info.len() + TAIL) * 2);
    let mut s = 0u8;
    for &bit in info.iter().chain(std::iter::repeat(&0).take(TAIL)) {
        let b = bit & 1;
        let (g1, g2) = outputs(s, b);
        out.push(g1);
        out.push(g2);
        s = ((s << 1) | b) & 0x0F;
    }
    out
}

/// Viterbi decode `bits` (hard, with `conf[i] == 0` marking an erasure) into
/// `n_info` information bits plus four tail bits.
///
/// Returns the decoded bits and the final path metric (number of corrected
/// coded-bit errors, weighted by confidence).
pub fn viterbi(bits: &[u8], conf: &[u8], n_info: usize) -> (Vec<u8>, u32) {
    let steps = n_info + TAIL;
    debug_assert!(bits.len() >= steps * 2);
    debug_assert!(conf.len() >= steps * 2);

    const INF: i32 = 1_000_000;
    let mut pm = [INF; STATES];
    pm[0] = 0;
    let mut decisions = vec![0u8; steps * STATES];
    let mut prevs = vec![0u8; steps * STATES];

    for step in 0..steps {
        let r1 = bits[2 * step] & 1;
        let r2 = bits[2 * step + 1] & 1;
        let w1 = conf[2 * step] as i32;
        let w2 = conf[2 * step + 1] as i32;
        let mut npm = [INF; STATES];
        for s in 0..STATES {
            if pm[s] >= INF {
                continue;
            }
            for b in 0..2u8 {
                let (o1, o2) = outputs(s as u8, b);
                let c1 = if o1 != r1 { w1 } else { 0 };
                let c2 = if o2 != r2 { w2 } else { 0 };
                let cost = c1 + c2;
                let ns = (((s as u8) << 1) | b) & 0x0F;
                let cand = pm[s] + cost;
                if cand < npm[ns as usize] {
                    npm[ns as usize] = cand;
                    decisions[step * STATES + ns as usize] = b;
                    prevs[step * STATES + ns as usize] = s as u8;
                }
            }
        }
        pm = npm;
    }

    // The four tail bits force the encoder back to state zero, so traceback
    // always starts there.
    let mut state = 0u8;
    let mut out = vec![0u8; steps];
    for step in (0..steps).rev() {
        let b = decisions[step * STATES + state as usize];
        out[step] = b;
        state = prevs[step * STATES + state as usize];
    }
    (out, pm[0].max(0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_noise_free() {
        let info: Vec<u8> = (0..100).map(|i| ((i * 7) % 3 == 0) as u8).collect();
        let coded = encode(&info);
        assert_eq!(coded.len(), (100 + TAIL) * 2);
        let conf = vec![1u8; coded.len()];
        let (decoded, metric) = viterbi(&coded, &conf, 100);
        assert_eq!(&decoded[..100], &info[..]);
        assert_eq!(metric, 0);
    }

    #[test]
    fn corrects_isolated_errors() {
        let info: Vec<u8> = (0..200).map(|i| ((i * 13 + 5) % 3 == 0) as u8).collect();
        let mut coded = encode(&info);
        let conf = vec![1u8; coded.len()];
        for i in [3usize, 77, 150] {
            coded[i] ^= 1;
        }
        let (decoded, _) = viterbi(&coded, &conf, 200);
        assert_eq!(&decoded[..200], &info[..]);
    }

    #[test]
    fn erasures_are_ignored() {
        let info: Vec<u8> = (0..80).map(|i| (i % 2) as u8).collect();
        let mut coded = encode(&info);
        let mut conf = vec![1u8; coded.len()];
        for i in (0..coded.len()).step_by(5) {
            coded[i] = 1 - coded[i];
            conf[i] = 0;
        }
        let (decoded, _) = viterbi(&coded, &conf, 80);
        assert_eq!(&decoded[..80], &info[..]);
    }
}
