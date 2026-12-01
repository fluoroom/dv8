//! M17 frame assembly and decoding.
//!
//! A frame is 384 bits on air: a 16-bit sync word followed by 368 payload
//! bits. Every payload goes through interleaving and the fixed randomizer;
//! FEC and puncturing differ per frame type.

use crate::consts::*;
use crate::lsf::Lsf;
use crate::{bits_to_bytes, bytes_to_bits, conv, golay, interleave, puncture, randomizer};

/// Frame type, determined by the sync word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// Link setup.
    Lsf,
    /// Stream (voice or data).
    Stream,
    /// Packet data.
    Packet,
    /// Bit error rate test.
    Bert,
}

impl FrameKind {
    /// Sync word for this frame type.
    pub const fn sync(self) -> u16 {
        match self {
            Self::Lsf => SYNC_LSF,
            Self::Stream => SYNC_STREAM,
            Self::Packet => SYNC_PACKET,
            Self::Bert => SYNC_BERT,
        }
    }

    /// Expected sync symbols (+-1).
    pub const fn sync_symbols(self) -> [f32; 8] {
        match self {
            Self::Lsf => SYNC_LSF_SYMBOLS,
            Self::Stream => SYNC_STREAM_SYMBOLS,
            Self::Packet => SYNC_PACKET_SYMBOLS,
            Self::Bert => SYNC_BERT_SYMBOLS,
        }
    }

    /// The frame type that this one becomes when the signal polarity is
    /// inverted. LSF and stream sync words are complements under 4FSK symbol
    /// negation, as are packet and BERT.
    pub const fn complement(self) -> Self {
        match self {
            Self::Lsf => Self::Stream,
            Self::Stream => Self::Lsf,
            Self::Packet => Self::Bert,
            Self::Bert => Self::Packet,
        }
    }

    /// Classify a 16-bit sync word.
    pub fn from_sync(word: u16) -> Option<Self> {
        match word {
            SYNC_LSF => Some(Self::Lsf),
            SYNC_STREAM => Some(Self::Stream),
            SYNC_PACKET => Some(Self::Packet),
            SYNC_BERT => Some(Self::Bert),
            _ => None,
        }
    }
}

/// A decoded stream frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamFrame {
    /// Full 16-bit frame number; bit 15 marks end of stream.
    pub fn_: u16,
    /// 3-bit LICH counter.
    pub lich_cnt: u8,
    /// 40-bit LSF chunk carried by this frame.
    pub lsf_chunk: [u8; 5],
    /// 16-byte payload (two Codec2 3200 frames for voice).
    pub payload: [u8; 16],
}

impl StreamFrame {
    /// Frame counter without the EOS bit.
    pub fn seq(&self) -> u16 {
        self.fn_ & 0x7FFF
    }

    /// True when this is the last frame of the stream.
    pub fn end(&self) -> bool {
        self.fn_ & 0x8000 != 0
    }
}

/// A decoded packet frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketFrame {
    /// 25 data bytes.
    pub data: [u8; 25],
    /// End-of-packet flag.
    pub eof: bool,
    /// Frame index when `eof` is false, valid byte count when true.
    pub counter: u8,
}

/// Result of decoding one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedFrame {
    /// Frame type.
    pub kind: FrameKind,
    /// Present for LSF frames.
    pub lsf: Option<Lsf>,
    /// Present for stream frames.
    pub stream: Option<StreamFrame>,
    /// Present for packet frames.
    pub packet: Option<PacketFrame>,
    /// Viterbi path metric (corrected coded bits, weighted).
    pub metric: u32,
}

/// Encode an LSF frame into 48 on-air bytes.
pub fn encode_lsf(lsf: &Lsf) -> [u8; 48] {
    let bits = bytes_to_bits(&lsf.to_bytes());
    let coded = conv::encode(&bits);
    let punctured = puncture::puncture(&coded, puncture::Puncture::Lsf);
    debug_assert_eq!(punctured.len(), FRAME_BITS);
    finish_frame(FrameKind::Lsf, punctured)
}

/// Encode a stream frame into 48 on-air bytes.
pub fn encode_stream(lsf_bytes: &[u8; 30], lich_cnt: u8, fn_: u16, payload: &[u8; 16]) -> [u8; 48] {
    let lich_cnt = lich_cnt % 6;
    let start = 5 * lich_cnt as usize;
    let mut raw = [0u8; 6];
    raw[..5].copy_from_slice(&lsf_bytes[start..start + 5]);
    raw[5] = lich_cnt << 5;

    let mut all = Vec::with_capacity(FRAME_BITS);
    // 48 raw LICH bits -> four Golay codewords = 96 bits.
    let raw_bits = bytes_to_bits(&raw);
    for word in 0..4 {
        let data = crate::bits_u32(&raw_bits, word * 12, 12) as u16;
        let code = golay::encode(data);
        for b in (0..24).rev() {
            all.push(((code >> b) & 1) as u8);
        }
    }

    // Frame number + 128 payload bits.
    let mut t1 = Vec::with_capacity(144);
    let mut fn_bits = [0u8; 2];
    fn_bits.copy_from_slice(&fn_.to_be_bytes());
    t1.extend(bytes_to_bits(&fn_bits));
    t1.extend(bytes_to_bits(payload));
    debug_assert_eq!(t1.len(), 144);
    let coded = conv::encode(&t1);
    let punctured = puncture::puncture(&coded, puncture::Puncture::Stream);
    debug_assert_eq!(punctured.len(), 272);
    all.extend(punctured);
    debug_assert_eq!(all.len(), FRAME_BITS);
    finish_frame(FrameKind::Stream, all)
}

/// Encode a packet frame.
pub fn encode_packet(data: &[u8; 25], eof: bool, counter: u8) -> [u8; 48] {
    let mut t1 = vec![0u8; 206];
    let db = bytes_to_bits(data);
    t1[..200].copy_from_slice(&db[..200]);
    t1[200] = eof as u8;
    for i in 0..5 {
        t1[201 + i] = (counter >> (4 - i)) & 1;
    }
    let coded = conv::encode(&t1);
    let punctured = puncture::puncture(&coded, puncture::Puncture::Packet);
    debug_assert_eq!(punctured.len(), FRAME_BITS);
    finish_frame(FrameKind::Packet, punctured)
}

fn finish_frame(kind: FrameKind, payload: Vec<u8>) -> [u8; 48] {
    let mut bits = interleave::interleave(&payload);
    randomizer::apply(&mut bits);
    let payload = bits_to_bytes(&bits);
    let mut out = [0u8; 48];
    out[..2].copy_from_slice(&kind.sync().to_be_bytes());
    out[2..].copy_from_slice(&payload);
    out
}

/// Decode a 368-bit payload. The caller has already resolved polarity.
pub fn decode_payload(kind: FrameKind, payload: &[u8; FRAME_BITS]) -> Option<DecodedFrame> {
    // `payload` is already a 368-element 0/1 bit array.
    let mut bits = payload.to_vec();
    randomizer::apply(&mut bits);
    let bits = interleave::deinterleave(&bits);

    match kind {
        FrameKind::Lsf => {
            let (dep, conf) = puncture::depuncture(&bits, 488, puncture::Puncture::Lsf);
            let (decoded, metric) = conv::viterbi(&dep, &conf, 240);
            let bytes = bits_to_bytes(&decoded[..240]);
            let lsf = Lsf::from_bytes(&bytes)?;
            Some(DecodedFrame {
                kind,
                lsf: Some(lsf),
                stream: None,
                packet: None,
                metric,
            })
        }
        FrameKind::Stream => {
            let lich_bits = &bits[..96];
            let stream_bits = &bits[96..];
            let mut raw = vec![0u8; 48];
            for word in 0..4 {
                let code = crate::bits_u32(lich_bits, word * 24, 24);
                let data = golay::decode(code)?;
                crate::bits_set_u32(&mut raw, word * 12, 12, data as u32);
            }
            let lich_cnt = crate::bits_u32(&raw, 40, 3) as u8;
            if lich_cnt > 5 {
                return None;
            }
            let lich_chunk = bits_to_bytes(&raw[..40]);
            let (dep, conf) = puncture::depuncture(stream_bits, 296, puncture::Puncture::Stream);
            let (decoded, metric) = conv::viterbi(&dep, &conf, 144);
            let fn_ = crate::bits_u32(&decoded, 0, 16) as u16;
            let payload: [u8; 16] = bits_to_bytes(&decoded[16..144]).try_into().ok()?;
            Some(DecodedFrame {
                kind,
                lsf: None,
                stream: Some(StreamFrame {
                    fn_,
                    lich_cnt,
                    lsf_chunk: lich_chunk.try_into().ok()?,
                    payload,
                }),
                packet: None,
                metric,
            })
        }
        FrameKind::Packet => {
            let (dep, conf) = puncture::depuncture(&bits, 420, puncture::Puncture::Packet);
            let (decoded, metric) = conv::viterbi(&dep, &conf, 206);
            let data: [u8; 25] = bits_to_bytes(&decoded[..200]).try_into().ok()?;
            let eof = decoded[200] & 1 != 0;
            let counter = crate::bits_u32(&decoded, 201, 5) as u8;
            Some(DecodedFrame {
                kind,
                lsf: None,
                stream: None,
                packet: Some(PacketFrame { data, eof, counter }),
                metric,
            })
        }
        FrameKind::Bert => None,
    }
}

/// Convert an on-air 48-byte frame into 192 symbol amplitudes.
pub fn frame_symbols(frame: &[u8; 48]) -> Vec<f32> {
    let bits = bytes_to_bits(frame);
    let mut syms = Vec::with_capacity(FRAME_SYMBOLS);
    for i in (0..bits.len()).step_by(2) {
        let dibit = (bits[i] << 1) | bits[i + 1];
        syms.push(DIBIT_TO_SYMBOL[dibit as usize]);
    }
    debug_assert_eq!(syms.len(), FRAME_SYMBOLS);
    syms
}

/// 192 preamble symbols: alternating +3 / -3, starting with +3.
pub fn preamble_symbols() -> Vec<f32> {
    (0..PREAMBLE_SYMBOLS)
        .map(|i| if i % 2 == 0 { 3.0 } else { -3.0 })
        .collect()
}

/// 192 end-of-transmission symbols: `0x555D` repeated 24 times.
pub fn eot_symbols() -> Vec<f32> {
    let mut syms = Vec::with_capacity(EOT_SYMBOLS);
    for _ in 0..24 {
        for dibit in [1u8, 1, 1, 1, 1, 1, 3, 1] {
            syms.push(DIBIT_TO_SYMBOL[dibit as usize]);
        }
    }
    debug_assert_eq!(syms.len(), EOT_SYMBOLS);
    syms
}

/// Read the sync word from a 48-byte frame.
pub fn frame_sync(frame: &[u8; 48]) -> u16 {
    u16::from_be_bytes([frame[0], frame[1]])
}

/// Extract the 368 payload bits from a 48-byte frame.
pub fn payload_bits(frame: &[u8; 48]) -> [u8; FRAME_BITS] {
    let bits = bytes_to_bits(frame);
    let mut out = [0u8; FRAME_BITS];
    out.copy_from_slice(&bits[16..384]);
    out
}

/// Slice 192 soft symbols into 384 bits (sync included).
pub fn symbols_to_bits(symbols: &[f32], outer: f32) -> Vec<u8> {
    // Indexed by dibit: 00 -> +1, 01 -> +3, 10 -> -1, 11 -> -3.
    let levels = [outer / 3.0, outer, -outer / 3.0, -outer];
    let mut bits = Vec::with_capacity(symbols.len() * 2);
    for &y in symbols {
        let mut best = 0usize;
        let mut best_err = f32::MAX;
        for (i, &l) in levels.iter().enumerate() {
            let e = (y - l).abs();
            if e < best_err {
                best_err = e;
                best = i;
            }
        }
        bits.push((best >> 1) as u8);
        bits.push((best & 1) as u8);
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_lsf() -> Lsf {
        Lsf {
            dst: dv8_core::Callsign::new("M17-REF").unwrap(),
            src: dv8_core::Callsign::new("N0CALL").unwrap(),
            type_: 0x0005,
            meta: {
                let mut m = [b' '; 14];
                m[0] = 0x11;
                m[1..9].copy_from_slice(b"M17 TEST");
                m
            },
        }
    }

    #[test]
    fn golden_lsf_frame() {
        let frame = encode_lsf(&test_lsf());
        let expected = [
            0x55, 0xF7, 0x83, 0xB8, 0x08, 0x84, 0x8C, 0xF7, 0x25, 0x6D, 0xBC, 0x89, 0x8E, 0x53,
            0x19, 0x88, 0x64, 0x58, 0x93, 0xC1, 0x99, 0x15, 0x8A, 0x1E, 0xBD, 0x8A, 0x6D, 0x70,
            0x79, 0xDA, 0x74, 0xD8, 0x42, 0x80, 0x8D, 0x55, 0x8C, 0xA2, 0xAF, 0x6A, 0xC6, 0x0B,
            0xA3, 0x54, 0xF9, 0x3D, 0x7D, 0xBB,
        ];
        assert_eq!(frame, expected);
        let decoded = decode_payload(FrameKind::Lsf, &payload_bits(&frame)).unwrap();
        assert_eq!(decoded.lsf, Some(test_lsf()));
        assert_eq!(decoded.metric, 0);
    }

    #[test]
    fn golden_stream_frame() {
        let lsf_bytes = test_lsf().to_bytes();
        let payload: [u8; 16] = core::array::from_fn(|i| 0xA0 + i as u8);
        let frame = encode_stream(&lsf_bytes, 2, 0x0123, &payload);
        let expected = [
            0xFF, 0x5D, 0x37, 0xFD, 0x69, 0xA6, 0x9F, 0x76, 0x10, 0x6F, 0x14, 0xDC, 0x07, 0x98,
            0x96, 0x38, 0x38, 0xDF, 0x88, 0xA8, 0xB9, 0xF3, 0x8A, 0xA5, 0x5C, 0xF8, 0x88, 0x6B,
            0x63, 0x32, 0xE3, 0x83, 0x49, 0xC2, 0x86, 0xD0, 0xA6, 0x99, 0xF2, 0x4F, 0xE9, 0x3A,
            0x31, 0x6A, 0x64, 0x19, 0xBF, 0xDE,
        ];
        assert_eq!(frame, expected);
        let decoded = decode_payload(FrameKind::Stream, &payload_bits(&frame)).unwrap();
        let s = decoded.stream.unwrap();
        assert_eq!(s.fn_, 0x0123);
        assert_eq!(s.lich_cnt, 2);
        assert_eq!(s.payload, payload);
        assert_eq!(s.lsf_chunk, [0xD1, 0x06, 0x00, 0x05, 0x11]);
        assert_eq!(s.seq(), 0x0123);
        assert!(!s.end());
    }

    #[test]
    fn symbols_roundtrip() {
        let frame = encode_lsf(&test_lsf());
        let syms = frame_symbols(&frame);
        assert_eq!(syms.len(), 192);
        let bits = symbols_to_bits(&syms, 3.0);
        let mut packed = [0u8; 48];
        for (i, &b) in bits.iter().enumerate() {
            dv8_core::bits::set(&mut packed, i, b != 0);
        }
        assert_eq!(packed, frame);
    }

    #[test]
    fn eot_pattern() {
        let eot = eot_symbols();
        assert_eq!(&eot[..8], &[3.0, 3.0, 3.0, 3.0, 3.0, 3.0, -3.0, 3.0]);
        assert_eq!(eot.len(), 192);
    }
}
