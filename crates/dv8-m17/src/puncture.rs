//! Puncturing patterns for the M17 convolutional code.

/// The three M17 puncturing schemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Puncture {
    /// LSF: 61-bit pattern with 15 zeros (488 -> 368).
    Lsf,
    /// Stream/BERT: every 12th bit dropped (296 -> 272).
    Stream,
    /// Packet: every 8th bit dropped (420 -> 368).
    Packet,
}

impl Puncture {
    /// True when coded bit `i` is transmitted.
    #[inline]
    pub fn keep(self, i: usize) -> bool {
        match self {
            Self::Lsf => {
                let m = i % 61;
                !(m >= 2 && m <= 58 && (m - 2) % 4 == 0)
            }
            Self::Stream => i % 12 != 11,
            Self::Packet => i % 8 != 7,
        }
    }

    /// Coded length before puncturing for a given information length.
    pub fn coded_len(self, info_bits: usize) -> usize {
        (info_bits + crate::conv::TAIL) * 2
    }

    /// Expected punctured length.
    pub fn punctured_len(self, info_bits: usize) -> usize {
        (0..self.coded_len(info_bits))
            .filter(|&i| self.keep(i))
            .count()
    }
}

/// Apply puncturing.
pub fn puncture(bits: &[u8], p: Puncture) -> Vec<u8> {
    bits.iter()
        .enumerate()
        .filter(|(i, _)| p.keep(*i))
        .map(|(_, &b)| b)
        .collect()
}

/// Insert erasures for punctured positions.
///
/// Returns the depunctured bit vector and a confidence vector where `0`
/// marks an erasure.
pub fn depuncture(bits: &[u8], target_len: usize, p: Puncture) -> (Vec<u8>, Vec<u8>) {
    let mut out = Vec::with_capacity(target_len);
    let mut conf = Vec::with_capacity(target_len);
    let mut src = 0;
    for i in 0..target_len {
        if p.keep(i) {
            let b = bits.get(src).copied().unwrap_or(0);
            out.push(b);
            conf.push(1u8);
            src += 1;
        } else {
            out.push(0);
            conf.push(0u8);
        }
    }
    (out, conf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths() {
        assert_eq!(Puncture::Lsf.coded_len(240), 488);
        assert_eq!(Puncture::Lsf.punctured_len(240), 368);
        assert_eq!(Puncture::Stream.coded_len(144), 296);
        assert_eq!(Puncture::Stream.punctured_len(144), 272);
        assert_eq!(Puncture::Packet.coded_len(206), 420);
        assert_eq!(Puncture::Packet.punctured_len(206), 368);
    }

    #[test]
    fn roundtrip_shape() {
        let bits: Vec<u8> = (0..488).map(|i| (i % 3 == 0) as u8).collect();
        let p = puncture(&bits, Puncture::Lsf);
        assert_eq!(p.len(), 368);
        let (d, conf) = depuncture(&p, 488, Puncture::Lsf);
        for i in 0..488 {
            if Puncture::Lsf.keep(i) {
                assert_eq!(d[i], bits[i]);
                assert_eq!(conf[i], 1);
            } else {
                assert_eq!(conf[i], 0);
            }
        }
    }
}
