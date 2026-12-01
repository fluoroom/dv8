//! YSF/C4FM receiver.

use dv8_core::dsp::{rrc, RxFrontEnd};
use dv8_core::event::{
    Codec, DvMode, HeaderInfo, HeaderKind, RxEvent, RxStatus, SyncInfo, VoiceFrame,
};
use dv8_core::{Callsign, Receiver};

use crate::consts::*;
use crate::csd::Csd;
use crate::fich::Fich;
use crate::frame;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Search,
    Payload { count: usize, invert: bool },
}

/// YSF receiver (V/D Mode 1).
pub struct YsfReceiver {
    front: RxFrontEnd,
    scratch: Vec<f32>,
    window: [f32; 20],
    win_len: usize,
    phase: Phase,
    symbols: Vec<f32>,
    status: RxStatus,
    last_csd: Option<Csd>,
    since_sync: u32,
    seq: u32,
}

impl Default for YsfReceiver {
    fn default() -> Self {
        Self::new()
    }
}

impl YsfReceiver {
    /// Create a receiver.
    pub fn new() -> Self {
        let taps = rrc::taps(0.2, SPS, 8);
        let mut front = RxFrontEnd::new(taps, SPS);
        front.set_timing_gains(0.12, 0.0005);
        Self {
            front,
            scratch: Vec::with_capacity(4096),
            window: [0.0; 20],
            win_len: 0,
            phase: Phase::Search,
            symbols: Vec::with_capacity(460),
            status: RxStatus {
                mode: DvMode::Ysf,
                level_db: -120.0,
                ..RxStatus::default()
            },
            last_csd: None,
            since_sync: 0,
            seq: 0,
        }
    }

    fn on_symbol(&mut self, sym: f32, events: &mut Vec<RxEvent>) {
        self.since_sync = self.since_sync.saturating_add(1);
        if self.since_sync > 1200 {
            self.status.synced = false;
        }

        if let Phase::Payload { count, invert } = self.phase {
            self.symbols.push(sym);
            if self.symbols.len() == PAYLOAD_SYMBOLS + 100 {
                let _ = count;
                self.phase = Phase::Search;
                self.finish_frame(invert, events);
            }
            return;
        }

        if self.win_len < 20 {
            self.window[self.win_len] = sym;
            self.win_len += 1;
            return;
        }
        self.window.copy_within(1.., 0);
        self.window[19] = sym;

        if let Some((score, invert)) = sync_score(&self.window) {
            if score > 0.72 {
                self.phase = Phase::Payload { count: 0, invert };
                self.symbols.clear();
                self.since_sync = 0;
                self.status.synced = true;
                self.status.inverted = invert;
                events.push(RxEvent::Sync(SyncInfo {
                    mode: DvMode::Ysf,
                    slot: 0,
                    confidence: score,
                    inverted: invert,
                    position: self.front.symbols(),
                }));
            }
        }
    }

    fn finish_frame(&mut self, invert: bool, events: &mut Vec<RxEvent>) {
        // 100 FICH symbols + 360 payload symbols.
        let all = &self.symbols;
        let amp = mean_abs(&all[100..]) * 1.5;
        let (bits, evm) = frame::symbols_to_bits(all, amp, invert);
        let (fich_bytes, payload) = match frame::split_bits(&bits) {
            Some(v) => v,
            None => return,
        };
        let f = match Fich::decode(&fich_bytes) {
            Some(f) => f,
            None => {
                self.status.frames_bad += 1;
                return;
            }
        };
        self.status.frames_ok += 1;
        self.status.level_db = dv8_core::amp_to_db(amp);
        self.status.snr_db = evm_to_snr(evm);
        self.status.timing_lock = self.front.timing_lock();
        self.status.inverted = invert;

        let (data, voice) = frame::split_payload(&payload);
        match f.fi {
            FI_HEADER => {
                if let Some(csd) = Csd::decode_block(&data) {
                    self.emit_header(csd, &f, events);
                }
            }
            FI_COMMUNICATIONS => {
                if let Some(csd) = Csd::decode_block(&data) {
                    self.emit_header(csd, &f, events);
                }
                for vf in frame::split_ambe(&voice) {
                    self.seq = self.seq.wrapping_add(1);
                    let mut data = [0u8; 16];
                    data[..9].copy_from_slice(&vf);
                    events.push(RxEvent::Voice(VoiceFrame {
                        mode: DvMode::Ysf,
                        slot: 0,
                        codec: Codec::Ambe72,
                        seq: self.seq,
                        bits: 72,
                        data,
                        confidence: evm_to_snr(evm),
                    }));
                }
            }
            FI_TERMINATOR => {
                events.push(RxEvent::End {
                    mode: DvMode::Ysf,
                    slot: 0,
                });
            }
            _ => {}
        }
    }

    fn emit_header(&mut self, csd: Csd, f: &Fich, events: &mut Vec<RxEvent>) {
        if self.last_csd == Some(csd) {
            return;
        }
        self.last_csd = Some(csd);
        events.push(RxEvent::Header(HeaderInfo {
            mode: DvMode::Ysf,
            slot: 0,
            kind: HeaderKind::VoiceHeader,
            src: Callsign::new(csd.src_str()).unwrap_or(Callsign::EMPTY),
            dst: Callsign::new(csd.dest_str()).unwrap_or(Callsign::EMPTY),
            rpt1: Callsign::EMPTY,
            rpt2: Callsign::EMPTY,
            id: f.dgid as u32,
            color_code: 0,
            call_type: f.cm as u8,
            text: dv8_core::Text::EMPTY,
        }));
    }
}

impl Receiver for YsfReceiver {
    fn process(&mut self, input: &[f32], events: &mut Vec<RxEvent>) {
        self.scratch.clear();
        self.front.process(input, &mut self.scratch);
        let symbols = std::mem::take(&mut self.scratch);
        for &s in &symbols {
            self.on_symbol(s, events);
        }
        self.scratch = symbols;
    }

    fn status(&self) -> RxStatus {
        let mut st = self.status;
        st.timing_lock = self.front.timing_lock();
        st
    }

    fn reset(&mut self) {
        self.front.reset();
        self.win_len = 0;
        self.phase = Phase::Search;
        self.symbols.clear();
        self.last_csd = None;
        self.since_sync = 0;
        self.seq = 0;
        self.status = RxStatus {
            mode: DvMode::Ysf,
            level_db: -120.0,
            ..RxStatus::default()
        };
    }
}

fn mean_abs(x: &[f32]) -> f32 {
    x.iter().map(|v| v.abs()).sum::<f32>() / x.len().max(1) as f32
}

/// Return `(abs(score), inverted)` for the best sync match.
fn sync_score(window: &[f32; 20]) -> Option<(f32, bool)> {
    let expected = sync_symbols();
    let energy: f32 = window.iter().map(|v| v * v).sum::<f32>().sqrt();
    if energy < 1e-9 {
        return None;
    }
    let norm = expected.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm < 1e-9 {
        return None;
    }
    let dot: f32 = window.iter().zip(expected.iter()).map(|(a, b)| a * b).sum();
    let score = dot / (energy * norm);
    Some((score.abs(), score < 0.0))
}

fn evm_to_snr(mse: f32) -> f32 {
    let signal = 5.0 / 9.0;
    if mse <= 1e-9 {
        60.0
    } else {
        (10.0 * (signal / mse).log10()).clamp(-20.0, 60.0)
    }
}
