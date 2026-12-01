//! P25 Phase 1 receiver.

use dv8_core::dsp::RxFrontEnd;
use dv8_core::event::{
    Codec, DvMode, HeaderInfo, HeaderKind, RxEvent, RxStatus, SyncInfo, VoiceFrame,
};
use dv8_core::{Callsign, Receiver, Text};

use crate::consts::*;
use crate::ldu::{self, LcInfo};
use crate::modem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Search,
    Collect {
        remaining: usize,
        invert: bool,
    },
    /// Locked to the 864-symbol LDU cadence; no per-LDU sync correlation.
    Locked,
}

/// P25 Phase 1 conventional voice receiver.
pub struct P25Receiver {
    front: RxFrontEnd,
    scratch: Vec<f32>,
    window: [f32; 24],
    win_len: usize,
    phase: Phase,
    symbols: Vec<f32>,
    status: RxStatus,
    last_lc: Option<LcInfo>,
    since_sync: u32,
    seq: u32,
    invert: bool,
}

impl Default for P25Receiver {
    fn default() -> Self {
        Self::new()
    }
}

impl P25Receiver {
    pub fn new() -> Self {
        let mut front = RxFrontEnd::new(modem::rc_taps(0.2, 10, 8), 10);
        front.set_timing_gains(0.12, 0.0005);
        Self {
            front,
            scratch: Vec::with_capacity(4096),
            window: [0.0; 24],
            win_len: 0,
            phase: Phase::Search,
            symbols: Vec::with_capacity(864),
            status: RxStatus {
                mode: DvMode::P25,
                level_db: -120.0,
                ..RxStatus::default()
            },
            last_lc: None,
            since_sync: 0,
            seq: 0,
            invert: false,
        }
    }

    fn on_symbol(&mut self, sym: f32, events: &mut Vec<RxEvent>) {
        self.since_sync = self.since_sync.saturating_add(1);
        if self.since_sync > 6000 {
            self.status.synced = false;
        }

        match self.phase {
            Phase::Collect { remaining, invert } => {
                self.symbols.push(sym);
                if remaining <= 1 {
                    self.finish(invert, events);
                } else {
                    self.phase = Phase::Collect {
                        remaining: remaining - 1,
                        invert,
                    };
                }
                return;
            }
            Phase::Locked => {
                self.symbols.push(sym);
                if self.symbols.len() >= 864 {
                    self.finish(self.invert, events);
                }
                return;
            }
            Phase::Search => {}
        }

        if self.win_len < 24 {
            self.window[self.win_len] = sym;
            self.win_len += 1;
            return;
        }
        self.window.copy_within(1.., 0);
        self.window[23] = sym;

        if let Some((score, invert)) = modem::sync_score(&self.window) {
            if score > 0.72 {
                self.symbols.clear();
                self.symbols.extend_from_slice(&self.window);
                self.invert = invert;
                self.phase = Phase::Collect {
                    remaining: 864 - 24,
                    invert,
                };
                self.win_len = 0;
                self.since_sync = 0;
                self.status.synced = true;
                self.status.inverted = invert;
                events.push(RxEvent::Sync(SyncInfo {
                    mode: DvMode::P25,
                    slot: 0,
                    confidence: score,
                    inverted: invert,
                    position: self.front.symbols(),
                }));
            }
        }
    }

    fn finish(&mut self, invert: bool, events: &mut Vec<RxEvent>) {
        if self.symbols.len() != 864 {
            return;
        }
        let amp = mean_abs(&self.symbols[24..]) * 1.5;
        let bits = modem::slice(&self.symbols, amp, invert);
        let mut bytes = [0u8; LDU_BYTES];
        for (i, &b) in bits.iter().enumerate() {
            if b != 0 {
                bytes[i >> 3] |= 0x80 >> (i & 7);
            }
        }
        let Some(info) = ldu::parse_ldu(&bytes) else {
            self.status.frames_bad += 1;
            self.symbols.clear();
            self.win_len = 0;
            self.phase = Phase::Search;
            return;
        };
        self.status.frames_ok += 1;
        self.status.level_db = dv8_core::amp_to_db(amp);
        self.status.snr_db = estimate_snr(&self.symbols[24..], amp);
        self.status.timing_lock = self.front.timing_lock();

        match info.duid {
            DUID_LDU1 | DUID_LDU2 => {
                if let Some(lc) = info.lc {
                    if self.last_lc != Some(lc) {
                        self.last_lc = Some(lc);
                        events.push(RxEvent::Header(HeaderInfo {
                            mode: DvMode::P25,
                            slot: 0,
                            kind: HeaderKind::VoiceHeader,
                            src: Callsign::new(&lc.src.to_string()).unwrap_or(Callsign::EMPTY),
                            dst: Callsign::new(&lc.dst.to_string()).unwrap_or(Callsign::EMPTY),
                            rpt1: Callsign::EMPTY,
                            rpt2: Callsign::EMPTY,
                            id: lc.dst,
                            color_code: (info.nac & 0xFF) as u8,
                            call_type: lc.lcf,
                            text: Text::EMPTY,
                        }));
                    }
                }
                for frame in info.voice {
                    self.seq = self.seq.wrapping_add(1);
                    let mut data = [0u8; 24];
                    data[..VOICE_BYTES].copy_from_slice(&frame);
                    events.push(RxEvent::Voice(VoiceFrame {
                        mode: DvMode::P25,
                        slot: 0,
                        codec: Codec::Imbe,
                        seq: self.seq,
                        bits: 144,
                        data,
                        confidence: self.status.snr_db,
                    }));
                }
            }
            DUID_TERM | DUID_TERM_LC => {
                events.push(RxEvent::End {
                    mode: DvMode::P25,
                    slot: 0,
                });
                self.symbols.clear();
                self.win_len = 0;
                self.phase = Phase::Search;
                return;
            }
            _ => {}
        }
        // The next LDU sync follows at a fixed 864-symbol cadence; stay
        // locked instead of re-correlating and risking a missed sync.
        self.symbols.clear();
        self.win_len = 0;
        self.phase = Phase::Locked;
    }
}

impl Receiver for P25Receiver {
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
        self.last_lc = None;
        self.since_sync = 0;
        self.seq = 0;
        self.invert = false;
        self.status = RxStatus {
            mode: DvMode::P25,
            level_db: -120.0,
            ..RxStatus::default()
        };
    }
}

fn mean_abs(x: &[f32]) -> f32 {
    x.iter().map(|v| v.abs()).sum::<f32>() / x.len().max(1) as f32
}

fn estimate_snr(symbols: &[f32], amp: f32) -> f32 {
    if symbols.is_empty() || amp < 1e-6 {
        return 0.0;
    }
    let scale = amp / 3.0;
    let mut err = 0.0f32;
    for &s in symbols {
        let v = s / scale;
        let level = if v.abs() > 2.0 {
            3.0 * v.signum()
        } else {
            v.signum()
        };
        let d = v - level;
        err += d * d;
    }
    err /= symbols.len() as f32;
    if err < 1e-9 {
        60.0
    } else {
        (10.0 * (5.0 / err).log10()).clamp(-20.0, 60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::P25Transmitter;
    use dv8_core::event::TxPayload;
    use dv8_core::Transmitter;

    #[test]
    fn loopback_header_and_voice() {
        let cfg = P25Config {
            nac: 0x293,
            src: 0x123456,
            dst: 0x789A,
            group: true,
        };
        let mut tx = P25Transmitter::new(cfg);
        let mut rx = P25Receiver::new();
        tx.key(true);
        let mut audio = vec![0.0f32; 960];
        let mut events = Vec::new();
        let mut headers = 0;
        let mut voices = 0;
        for i in 0..320 {
            let mut v = VoiceFrame::empty(DvMode::P25, Codec::Imbe);
            v.bits = 144;
            v.data[..VOICE_BYTES].copy_from_slice(&SILENCE_IMBE);
            let _ = tx.push(TxPayload::Voice(v));
            tx.pull(&mut audio);
            rx.process(&audio, &mut events);
            headers += events
                .iter()
                .filter(|e| matches!(e, RxEvent::Header(_)))
                .count();
            voices += events
                .iter()
                .filter(|e| matches!(e, RxEvent::Voice(_)))
                .count();
            events.clear();
            let _ = i;
        }
        assert!(headers > 0, "no header");
        assert!(voices > 0, "no voice");
    }
}
