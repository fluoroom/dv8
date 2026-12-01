//! P25 Phase 1 LDU assembly and parsing.

use crate::bch;
use crate::consts::*;
use crate::hamming;
use crate::rs;

fn advance_status(start: usize, ss0: &mut usize, ss1: &mut usize) {
    while *ss0 < start {
        *ss0 += SS_INCREMENT;
        *ss1 += SS_INCREMENT;
    }
}

fn status_skip(i: usize, ss0: &mut usize, ss1: &mut usize) -> bool {
    if i == *ss0 {
        *ss0 += SS_INCREMENT;
        true
    } else if i == *ss1 {
        *ss1 += SS_INCREMENT;
        true
    } else {
        false
    }
}

/// Write `bits` into the LDU bit range `[start, stop)`, skipping status
/// symbols exactly as P25 does.
pub fn put_bits(out: &mut [u8], start: usize, stop: usize, bits: &[u8]) {
    let (mut ss0, mut ss1) = (SS0_START, SS1_START);
    advance_status(start, &mut ss0, &mut ss1);
    let mut n = 0usize;
    for i in start..stop {
        if status_skip(i, &mut ss0, &mut ss1) {
            continue;
        }
        if bits.get(n).copied().unwrap_or(0) != 0 {
            out[i >> 3] |= 0x80 >> (i & 7);
        }
        n += 1;
    }
}

/// Read the LDU bit range `[start, stop)`, skipping status symbols.
pub fn get_bits(input: &[u8], start: usize, stop: usize) -> Vec<u8> {
    let (mut ss0, mut ss1) = (SS0_START, SS1_START);
    advance_status(start, &mut ss0, &mut ss1);
    let mut out = Vec::with_capacity(stop - start);
    for i in start..stop {
        if status_skip(i, &mut ss0, &mut ss1) {
            continue;
        }
        out.push((input[i >> 3] >> (7 - (i & 7))) & 1);
    }
    out
}

/// Link-control information decoded from an LDU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LcInfo {
    pub lcf: u8,
    pub mfid: u8,
    pub emergency: bool,
    pub src: u32,
    pub dst: u32,
}

/// Parsed LDU.
#[derive(Debug, Clone)]
pub struct LduInfo {
    pub nac: u16,
    pub duid: u8,
    pub voice: [[u8; VOICE_BYTES]; VOICE_FRAMES],
    pub lc: Option<LcInfo>,
}

/// Build a 216-byte LDU1 with 9 IMBE wire frames and a group/private LC.
pub fn build_ldu1(cfg: &P25Config, voice: &[[u8; VOICE_BYTES]; VOICE_FRAMES]) -> [u8; LDU_BYTES] {
    build(cfg, DUID_LDU1, voice, true)
}

/// Build a 216-byte LDU2 (encryption link control, unencrypted).
pub fn build_ldu2(cfg: &P25Config, voice: &[[u8; VOICE_BYTES]; VOICE_FRAMES]) -> [u8; LDU_BYTES] {
    build(cfg, DUID_LDU2, voice, false)
}

fn build(
    cfg: &P25Config,
    duid: u8,
    voice: &[[u8; VOICE_BYTES]; VOICE_FRAMES],
    ldu1: bool,
) -> [u8; LDU_BYTES] {
    let mut out = [0u8; LDU_BYTES];
    out[..SYNC_BYTES.len()].copy_from_slice(&SYNC_BYTES);

    let nid = bch::nid_bytes(cfg.nac, duid, true);
    put_bits(&mut out, 48, 114, &bytes_to_bits(&nid));

    for (i, frame) in voice.iter().enumerate() {
        let (start, stop) = VOICE_RANGES[i];
        put_bits(&mut out, start, stop, &bytes_to_bits(frame));
    }

    let lc = if ldu1 { lc1_bytes(cfg) } else { lc2_bytes() };
    for (i, chunk) in lc.chunks(3).enumerate() {
        let three = [chunk[0], chunk[1], chunk[2]];
        let five = hamming::encode_chunk(&three);
        let (start, stop) = LC_RANGES[i];
        put_bits(&mut out, start, stop, &bytes_to_bits(&five));
    }
    out
}

fn lc1_bytes(cfg: &P25Config) -> [u8; 18] {
    let mut data = [0u8; 9];
    data[0] = if cfg.group { LCF_GROUP } else { LCF_PRIVATE };
    data[1] = 0x00; // manufacturer ID
    data[2] = 0x00; // emergency clear
    if cfg.group {
        data[4] = (cfg.dst >> 8) as u8;
        data[5] = cfg.dst as u8;
    } else {
        data[3] = (cfg.dst >> 16) as u8;
        data[4] = (cfg.dst >> 8) as u8;
        data[5] = cfg.dst as u8;
    }
    data[6] = (cfg.src >> 16) as u8;
    data[7] = (cfg.src >> 8) as u8;
    data[8] = cfg.src as u8;
    rs::encode_241213(&data)
}

fn lc2_bytes() -> [u8; 18] {
    let mut data = [0u8; 12];
    data[9] = ALGO_UNENCRYPT;
    rs::encode_24169(&data)
}

/// Parse a 216-byte LDU: NID, nine IMBE frames, and link control when clean.
pub fn parse_ldu(input: &[u8; LDU_BYTES]) -> Option<LduInfo> {
    let nid_bits = get_bits(input, 48, 114);
    if nid_bits.len() != 64 {
        return None;
    }
    let mut nid = [0u8; 8];
    for (i, &b) in nid_bits.iter().enumerate() {
        if b != 0 {
            nid[i >> 3] |= 0x80 >> (i & 7);
        }
    }
    let (nac, duid) = bch::nid_info(&nid);
    if !bch::nid_parity_ok(&nid) {
        return None;
    }

    let mut voice = [[0u8; VOICE_BYTES]; VOICE_FRAMES];
    for (i, (start, stop)) in VOICE_RANGES.iter().enumerate() {
        let bits = get_bits(input, *start, *stop);
        for (j, &b) in bits.iter().enumerate() {
            if b != 0 {
                voice[i][j >> 3] |= 0x80 >> (j & 7);
            }
        }
    }

    let mut lc_bytes = [0u8; 18];
    for (i, (start, stop)) in LC_RANGES.iter().enumerate() {
        let bits = get_bits(input, *start, *stop);
        let mut five = [0u8; 5];
        for (j, &b) in bits.iter().enumerate() {
            if b != 0 {
                five[j >> 3] |= 0x80 >> (j & 7);
            }
        }
        let three = hamming::decode_chunk(&five);
        lc_bytes[i * 3..i * 3 + 3].copy_from_slice(&three);
    }

    let lc = if duid == DUID_LDU1 && rs::syndromes_ok(&lc_bytes, 12) {
        parse_lc(&lc_bytes)
    } else {
        None
    };

    Some(LduInfo {
        nac,
        duid,
        voice,
        lc,
    })
}

fn parse_lc(rs: &[u8; 18]) -> Option<LcInfo> {
    let lcf = rs[0];
    if lcf != LCF_GROUP && lcf != LCF_PRIVATE {
        return None;
    }
    let (dst, src) = if lcf == LCF_GROUP {
        (
            (u32::from(rs[4]) << 8) | u32::from(rs[5]),
            (u32::from(rs[6]) << 16) | (u32::from(rs[7]) << 8) | u32::from(rs[8]),
        )
    } else {
        (
            (u32::from(rs[3]) << 16) | (u32::from(rs[4]) << 8) | u32::from(rs[5]),
            (u32::from(rs[6]) << 16) | (u32::from(rs[7]) << 8) | u32::from(rs[8]),
        )
    };
    Some(LcInfo {
        lcf,
        mfid: rs[1],
        emergency: rs[2] & 0x80 != 0,
        src,
        dst,
    })
}

/// Build an 18-byte simple terminator (TDU): sync + NID, rest idle zeros.
pub fn build_tdu(cfg: &P25Config) -> [u8; TDU_BYTES] {
    let mut out = [0u8; TDU_BYTES];
    out[..SYNC_BYTES.len()].copy_from_slice(&SYNC_BYTES);
    let nid = bch::nid_bytes(cfg.nac, DUID_TERM, false);
    put_bits(&mut out, 48, 114, &bytes_to_bits(&nid));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_ranges() {
        let bits = get_bits(&[0u8; LDU_BYTES], 0, 1728);
        // 24 status pairs removed from 1728 bits.
        assert_eq!(bits.len(), 1728 - 48);
    }
}
