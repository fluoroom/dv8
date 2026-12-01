//! K=5 rate-1/2 convolutional code used by the YSF FICH and CSD.

/// Encoder states.
pub const STATES: usize = 16;
/// Tail bits appended by [`encode`].
pub const TAIL: usize = 4;

#[inline]
fn outputs(s: u8, b: u8) -> (u8, u8) {
    // G1 = 1 + D^3 + D^4, G2 = 1 + D + D^2 + D^4
    let g1 = b ^ ((s >> 2) & 1) ^ ((s >> 3) & 1);
    let g2 = b ^ (s & 1) ^ ((s >> 1) & 1) ^ ((s >> 3) & 1);
    (g1, g2)
}

/// Encode information bits, appending four zero tail bits.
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

/// Viterbi decode `bits` into `n_info` information bits plus tail.
///
/// `conf[i] == 0` marks an erasure (only used if a frontend punctures).
pub fn viterbi(bits: &[u8], conf: &[u8], n_info: usize) -> (Vec<u8>, u32) {
    let steps = n_info + TAIL;
    debug_assert!(bits.len() >= steps * 2);
    const INF: i32 = 1_000_000;
    let mut pm = [INF; STATES];
    pm[0] = 0;
    let mut decisions = vec![0u8; steps * STATES];
    let mut prevs = vec![0u8; steps * STATES];

    for step in 0..steps {
        let r1 = bits[2 * step] & 1;
        let r2 = bits[2 * step + 1] & 1;
        let w1 = conf.get(2 * step).copied().unwrap_or(1) as i32;
        let w2 = conf.get(2 * step + 1).copied().unwrap_or(1) as i32;
        let mut npm = [INF; STATES];
        for s in 0..STATES {
            if pm[s] >= INF {
                continue;
            }
            for b in 0..2u8 {
                let (o1, o2) = outputs(s as u8, b);
                let c1 = if o1 != r1 { w1 } else { 0 };
                let c2 = if o2 != r2 { w2 } else { 0 };
                let ns = (((s as u8) << 1) | b) & 0x0F;
                let cand = pm[s] + c1 + c2;
                if cand < npm[ns as usize] {
                    npm[ns as usize] = cand;
                    decisions[step * STATES + ns as usize] = b;
                    prevs[step * STATES + ns as usize] = s as u8;
                }
            }
        }
        pm = npm;
    }

    let mut state = 0u8;
    let mut out = vec![0u8; steps];
    for step in (0..steps).rev() {
        out[step] = decisions[step * STATES + state as usize];
        state = prevs[step * STATES + state as usize];
    }
    (out, pm[0].max(0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let info: Vec<u8> = (0..96).map(|i| ((i * 7) % 5 < 2) as u8).collect();
        let coded = encode(&info);
        assert_eq!(coded.len(), 200);
        let conf = vec![1u8; coded.len()];
        let (dec, metric) = viterbi(&coded, &conf, 96);
        assert_eq!(&dec[..96], &info[..]);
        assert_eq!(metric, 0);
    }

    #[test]
    fn corrects_errors() {
        let info: Vec<u8> = (0..176).map(|i| ((i * 11 + 1) % 3 == 0) as u8).collect();
        let mut coded = encode(&info);
        for i in [0usize, 77, 200, 359] {
            coded[i] ^= 1;
        }
        let conf = vec![1u8; coded.len()];
        let (dec, _) = viterbi(&coded, &conf, 176);
        assert_eq!(&dec[..176], &info[..]);
    }
}
