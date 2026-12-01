//! K=3 rate-1/2 convolutional code for the D-STAR header.

/// Encode 328 information bits plus two zero tail bits into 660 coded bits.
pub fn encode(info: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity((info.len() + 2) * 2);
    let (mut d1, mut d2) = (0u8, 0u8);
    for &d in info.iter().chain(std::iter::repeat(&0).take(2)) {
        let d = d & 1;
        let g1 = d ^ d1 ^ d2;
        let g0 = d ^ d2;
        out.push(g1);
        out.push(g0);
        d2 = d1;
        d1 = d;
    }
    out
}

/// Viterbi decode 660 bits into `n_info` information bits plus two tail bits.
pub fn viterbi(bits: &[u8], n_info: usize) -> (Vec<u8>, u32) {
    let steps = n_info + 2;
    debug_assert!(bits.len() >= steps * 2);
    const INF: i32 = 1_000_000;
    let mut pm = [INF; 4];
    pm[0] = 0;
    let mut decisions = vec![0u8; steps * 4];
    let mut prevs = vec![0u8; steps * 4];

    for step in 0..steps {
        let r1 = bits[2 * step] & 1;
        let r2 = bits[2 * step + 1] & 1;
        let mut npm = [INF; 4];
        for s in 0..4u8 {
            if pm[s as usize] >= INF {
                continue;
            }
            let d1 = (s >> 1) & 1;
            let d2 = s & 1;
            for d in 0..2u8 {
                let g1 = d ^ d1 ^ d2;
                let g0 = d ^ d2;
                let cost = (g1 != r1) as i32 + (g0 != r2) as i32;
                let ns = ((d << 1) | d1) as usize;
                let cand = pm[s as usize] + cost;
                if cand < npm[ns] {
                    npm[ns] = cand;
                    decisions[step * 4 + ns] = d;
                    prevs[step * 4 + ns] = s;
                }
            }
        }
        pm = npm;
    }

    let mut state = 0u8;
    let mut out = vec![0u8; steps];
    for step in (0..steps).rev() {
        let d = decisions[step * 4 + state as usize];
        out[step] = d;
        state = prevs[step * 4 + state as usize];
    }
    (out, pm[0].max(0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let info: Vec<u8> = (0..328).map(|i| ((i * 7) % 5 < 2) as u8).collect();
        let coded = encode(&info);
        assert_eq!(coded.len(), 660);
        let (decoded, metric) = viterbi(&coded, 328);
        assert_eq!(&decoded[..328], &info[..]);
        assert_eq!(metric, 0);
    }

    #[test]
    fn corrects_single_errors() {
        let info: Vec<u8> = (0..328).map(|i| ((i * 13 + 1) % 3 == 0) as u8).collect();
        let mut coded = encode(&info);
        for i in [0usize, 111, 400, 659] {
            coded[i] ^= 1;
        }
        let (decoded, _) = viterbi(&coded, 328);
        assert_eq!(&decoded[..328], &info[..]);
    }
}
