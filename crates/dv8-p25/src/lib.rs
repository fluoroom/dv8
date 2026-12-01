//! # dv8-p25
//!
//! P25 Phase 1 (FDMA, C4FM) conventional voice link layer.
//!
//! The mode handles the 9600 bps air interface: 48-bit frame sync, 64-bit
//! NID (BCH), 216-byte LDUs with status-symbol interleaving, Hamming/RS
//! protected link control, and nine 18-byte IMBE voice frames per LDU. IMBE
//! itself is a vocoder and lives in the frontend, like every other dv8 codec.
//!
//! Not implemented yet: HDU, TSDU/PDU/CSBK, trunking, encryption, RS error
//! correction of the link control (clean frames are accepted), and P25 Phase 2.

#![forbid(unsafe_code)]

pub mod bch;
pub mod consts;
pub mod hamming;
pub mod ldu;
pub mod modem;
pub mod rs;
pub mod rx;
pub mod tx;

pub use consts::P25Config;
pub use ldu::{build_ldu1, build_ldu2, parse_ldu, LduInfo};
pub use rx::P25Receiver;
pub use tx::P25Transmitter;

#[cfg(test)]
mod tests {
    use super::*;

    fn from_hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn nid_bch_matches_mmdvm() {
        let n = bch::nid_bytes(0x293, consts::DUID_LDU1, true);
        assert_eq!(n, [0x29, 0x35, 0x55, 0xEF, 0x2C, 0x65, 0x34, 0x37]);
    }

    #[test]
    fn golden_ldu1_lc() {
        let empty = [[0u8; 18]; 9];
        let got = build_ldu1(
            &P25Config {
                nac: 0x293,
                src: 0x123456,
                dst: 0x789A,
                group: true,
            },
            &empty,
        );
        let want = from_hex("5575F5FF77FF2935547BCB194D0DC0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000788B5A500000000000000000000000000000000000000478C5115A40000000000000000000000000000000000002313419890D000000000000000000000000000000000000016C1C2D3D300000000000000000000000000000000000009A825DA5C7C0000000000000000000000000000000000000000000000000000000000000000000000000000000000");
        assert_eq!(got.to_vec(), want);
    }

    #[test]
    fn golden_ldu2_lc() {
        let empty = [[0u8; 18]; 9];
        let got = build_ldu2(
            &P25Config {
                nac: 0x293,
                src: 0x123456,
                dst: 0x789A,
                group: true,
            },
            &empty,
        );
        let want = from_hex("5575F5FF77FF293AB8A4EFB09A8AC0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000020E000000000000000000000000000000000000000000000AE8B48B64900000000000000000000000000000000000009A8F4F1FD600000000000000000000000000000000000000000000000000000000000000000000000000000000000");
        assert_eq!(got.to_vec(), want);
    }
}
