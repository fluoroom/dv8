//! M17 receiver: discriminator audio in, decoded events out.

use dv8_core::dsp::{rrc, RxFrontEnd};
use dv8_core::event::{
    Codec, DvMode, HeaderInfo, HeaderKind, RxEvent, RxStatus, SyncInfo, VoiceFrame,
};
use dv8_core::{Callsign, Receiver};

use crate::consts::*;
use crate::frame::{self, DecodedFrame, FrameKind};
use crate::lsf::Lsf;

/// M17 receiver state machine.
pub struct M17Receiver {
    front: RxFrontEnd,
    scratch: Vec<f32>,
    window: [f32; 8],
    win_len: usize,
    collecting: bool,
    kind: FrameKind,
    symbols: Vec<f32>,
    amp: f32,
    polarity: Option<bool>,
    chunks: [[u8; 5]; 6],
    chunk_valid: [bool; 6],
    lsf: Option<Lsf>,
    last_header: Option<Lsf>,
    status: RxStatus,
    since_sync: u32,
    invert: bool,
}

impl Default for M17Receiver {
    fn default() -> Self {
        Self::new()
    }
}

impl M17Receiver {
    /// Create a receiver with the M17 RRC parameters.
    pub fn new() -> Self {
        let taps = rrc::taps(0.5, SPS, 8);
        Self {
            front: RxFrontEnd::new(taps, SPS),
            scratch: Vec::with_capacity(4096),
            window: [0.0; 8],
            win_len: 0,
            collecting: false,
            kind: FrameKind::Lsf,
            symbols: Vec::with_capacity(PAYLOAD_SYMBOLS),
            amp: 1.0,
            polarity: None,
            chunks: [[0; 5]; 6],
            chunk_valid: [false; 6],
            lsf: None,
            last_header: None,
            status: RxStatus {
                mode: DvMode::M17,
                level_db: -120.0,
                ..RxStatus::default()
            },
            since_sync: 0,
            invert: false,
        }
    }

    /// The most recently decoded link setup, if any.
    pub fn lsf(&self) -> Option<Lsf> {
        self.lsf
    }

    fn on_symbol(&mut self, sym: f32, events: &mut Vec<RxEvent>) {
        self.since_sync = self.since_sync.saturating_add(1);
        if self.since_sync > 400 {
            self.status.synced = false;
        }

        if self.collecting {
            self.symbols.push(sym);
            if self.symbols.len() == PAYLOAD_SYMBOLS {
                self.collecting = false;
                self.finish_frame(events);
            }
            return;
        }

        if self.win_len < 8 {
            self.window[self.win_len] = sym;
            self.win_len += 1;
            return;
        }
        self.window.copy_within(1.., 0);
        self.window[7] = sym;

        let (kind, score) = best_sync(&self.window);
        if score > 0.70 {
            self.kind = kind;
            self.collecting = true;
            self.symbols.clear();
            self.amp = 0.7 * self.amp + 0.3 * mean_abs(&self.window);
            self.since_sync = 0;
            self.status.synced = true;
            self.status.slot = 0;
            events.push(RxEvent::Sync(SyncInfo {
                mode: DvMode::M17,
                slot: 0,
                confidence: score,
                inverted: self.polarity.unwrap_or(false),
                position: self.front.symbols(),
            }));
        }
    }

    fn finish_frame(&mut self, events: &mut Vec<RxEvent>) {
        let amp = self.amp.max(1e-6);
        let (primary_bits, evm) = slice(&self.symbols, amp, false);
        let primary = frame::decode_payload(self.kind, &primary_bits);

        let (decoded, inverted) = match primary {
            Some(d) => (d, false),
            None => {
                let (alt_bits, alt_evm) = slice(&self.symbols, amp, true);
                let _ = alt_evm;
                match frame::decode_payload(self.kind.complement(), &alt_bits) {
                    Some(d) => (d, true),
                    None => {
                        self.status.frames_bad += 1;
                        return;
                    }
                }
            }
        };
        self.invert = inverted;
        self.polarity = Some(inverted);
        self.status.inverted = inverted;
        self.status.frames_ok += 1;
        self.status.level_db = dv8_core::amp_to_db(amp);
        self.status.snr_db = evm_to_snr(evm);
        self.status.timing_lock = self.front.timing_lock();
        self.status.bit_errors += decoded.metric as u64;
        self.status.bits_total += 400;

        match decoded.kind {
            FrameKind::Lsf => {
                if let Some(lsf) = decoded.lsf {
                    self.lsf = Some(lsf);
                    self.last_header = Some(lsf);
                    events.push(RxEvent::Header(header_info(&lsf)));
                }
            }
            FrameKind::Stream => {
                if let Some(s) = decoded.stream {
                    self.absorb_lich(&s, events);
                    self.emit_stream(&s, events);
                }
            }
            FrameKind::Packet => {
                if let Some(p) = decoded.packet {
                    let mut data = [0u8; 32];
                    data[..25].copy_from_slice(&p.data);
                    events.push(RxEvent::Data {
                        mode: DvMode::M17,
                        slot: 0,
                        kind: p.counter | ((p.eof as u8) << 5),
                        bits: 200,
                        data,
                    });
                }
            }
            FrameKind::Bert => {}
        }
    }

    fn absorb_lich(&mut self, s: &frame::StreamFrame, events: &mut Vec<RxEvent>) {
        let idx = (s.lich_cnt as usize).min(5);
        self.chunks[idx] = s.lsf_chunk;
        self.chunk_valid[idx] = true;
        if self.chunk_valid.iter().all(|&v| v) {
            let mut bytes = [0u8; 30];
            for (i, chunk) in self.chunks.iter().enumerate() {
                bytes[i * 5..i * 5 + 5].copy_from_slice(chunk);
            }
            if let Some(lsf) = Lsf::from_bytes(&bytes) {
                self.chunk_valid = [false; 6];
                if self.last_header != Some(lsf) {
                    self.lsf = Some(lsf);
                    self.last_header = Some(lsf);
                    events.push(RxEvent::Header(header_info(&lsf)));
                }
            }
        }
    }

    fn emit_stream(&mut self, s: &frame::StreamFrame, events: &mut Vec<RxEvent>) {
        let voice = self.lsf.map(|l| l.is_voice()).unwrap_or(true);
        if voice {
            let mut data = [0u8; 24];
            data[..16].copy_from_slice(&s.payload);
            events.push(RxEvent::Voice(VoiceFrame {
                mode: DvMode::M17,
                slot: 0,
                codec: Codec::Codec2_3200,
                seq: s.seq() as u32,
                bits: 128,
                data,
                confidence: 1.0,
            }));
        } else {
            let mut data = [0u8; 32];
            data[..16].copy_from_slice(&s.payload);
            events.push(RxEvent::Data {
                mode: DvMode::M17,
                slot: 0,
                kind: self.lsf.map(|l| l.data_type()).unwrap_or(0),
                bits: 128,
                data,
            });
        }
        if s.end() {
            events.push(RxEvent::End {
                mode: DvMode::M17,
                slot: 0,
            });
        }
    }
}

impl Receiver for M17Receiver {
    fn process(&mut self, input: &[f32], events: &mut Vec<RxEvent>) {
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.clear();
        self.scratch = scratch;
        self.front.process(input, &mut self.scratch);
        let symbols = std::mem::take(&mut self.scratch);
        for &s in &symbols {
            self.on_symbol(s, events);
        }
        self.scratch = symbols;
        self.front.set_timing_gains(0.03, 0.0002);
    }

    fn status(&self) -> RxStatus {
        let mut st = self.status;
        st.timing_lock = self.front.timing_lock();
        st.inverted = self.polarity.unwrap_or(false);
        st
    }

    fn reset(&mut self) {
        self.front.reset();
        self.win_len = 0;
        self.collecting = false;
        self.symbols.clear();
        self.chunks = [[0; 5]; 6];
        self.chunk_valid = [false; 6];
        self.lsf = None;
        self.last_header = None;
        self.since_sync = 0;
        self.status = RxStatus {
            mode: DvMode::M17,
            level_db: -120.0,
            ..RxStatus::default()
        };
    }
}

fn mean_abs(x: &[f32]) -> f32 {
    x.iter().map(|v| v.abs()).sum::<f32>() / x.len().max(1) as f32
}

/// Find the best positive sync correlation. An inverted LSF looks exactly like
/// a stream sync, so the caller tries the complementary interpretation when
/// decoding fails.
fn best_sync(window: &[f32; 8]) -> (FrameKind, f32) {
    let mut best = (FrameKind::Lsf, -1.0f32);
    let energy: f32 = window.iter().map(|v| v * v).sum::<f32>().sqrt();
    if energy < 1e-9 {
        return (FrameKind::Lsf, 0.0);
    }
    for kind in [
        FrameKind::Lsf,
        FrameKind::Stream,
        FrameKind::Packet,
        FrameKind::Bert,
    ] {
        let pat = kind.sync_symbols();
        let dot: f32 = window.iter().zip(pat.iter()).map(|(a, b)| a * b).sum();
        let score = dot / (energy * 8.0f32.sqrt());
        if score > best.1 {
            best = (kind, score);
        }
    }
    best
}

/// Slice 184 symbols into 368 bits, optionally inverting polarity.
fn slice(symbols: &[f32], amp: f32, invert: bool) -> ([u8; FRAME_BITS], f32) {
    let mut bits = [0u8; FRAME_BITS];
    let mut err = 0.0f32;
    for (i, &y0) in symbols.iter().enumerate().take(PAYLOAD_SYMBOLS) {
        let y = if invert { -y0 } else { y0 };
        let n = y / amp;
        let (dibit, nearest) = if n > 2.0 / 3.0 {
            (1u8, 1.0f32)
        } else if n > 0.0 {
            (0u8, 1.0 / 3.0)
        } else if n > -2.0 / 3.0 {
            (2u8, -1.0 / 3.0)
        } else {
            (3u8, -1.0f32)
        };
        let d = n - nearest;
        err += d * d;
        bits[2 * i] = dibit >> 1;
        bits[2 * i + 1] = dibit & 1;
    }
    let mse = err / PAYLOAD_SYMBOLS as f32;
    (bits, mse)
}

fn evm_to_snr(mse: f32) -> f32 {
    // Mean square of the 4FSK constellation is 5/9.
    let signal = 5.0 / 9.0;
    if mse <= 1e-9 {
        60.0
    } else {
        (10.0 * (signal / mse).log10()).clamp(-20.0, 60.0)
    }
}

fn header_info(lsf: &Lsf) -> HeaderInfo {
    HeaderInfo {
        mode: DvMode::M17,
        slot: 0,
        kind: HeaderKind::LinkSetup,
        src: lsf.src,
        dst: lsf.dst,
        rpt1: Callsign::EMPTY,
        rpt2: Callsign::EMPTY,
        id: lsf.type_ as u32,
        color_code: 0,
        call_type: lsf.data_type(),
        text: lsf.text(),
    }
}

/// Decode a captured 48-byte frame (debug helper and test harness).
pub fn decode_frame_bytes(bytes: &[u8; 48]) -> Option<DecodedFrame> {
    let kind = FrameKind::from_sync(frame::frame_sync(bytes))?;
    frame::decode_payload(kind, &frame::payload_bits(bytes))
}
