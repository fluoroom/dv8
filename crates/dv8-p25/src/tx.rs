//! P25 Phase 1 transmitter.

use std::collections::VecDeque;

use dv8_core::dsp::shaper::StreamShaper;
use dv8_core::event::{Codec, DvMode, TxPayload, TxStatus};
use dv8_core::{DvError, Transmitter};

use crate::consts::*;
use crate::ldu;
use crate::modem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TxState {
    Idle,
    Preamble,
    Ldu1,
    Ldu2,
    Terminator,
    Done,
}

/// Streaming P25 Phase 1 transmitter.
pub struct P25Transmitter {
    cfg: P25Config,
    shaper: StreamShaper,
    gain: f32,
    state: TxState,
    queue: VecDeque<[u8; VOICE_BYTES]>,
    keyed: bool,
    status: TxStatus,
}

impl P25Transmitter {
    pub fn new(cfg: P25Config) -> Self {
        Self {
            cfg,
            shaper: StreamShaper::new(modem::rc_taps(0.2, 10, 8), 10),
            gain: 0.5,
            state: TxState::Idle,
            queue: VecDeque::with_capacity(64),
            keyed: false,
            status: TxStatus::default(),
        }
    }

    pub fn set_config(&mut self, cfg: P25Config) {
        self.cfg = cfg;
    }

    pub fn config(&self) -> P25Config {
        self.cfg
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 1.0);
    }

    pub fn gain(&self) -> f32 {
        self.gain
    }

    fn take_frames(&mut self) -> [[u8; VOICE_BYTES]; VOICE_FRAMES] {
        let mut out = [[0u8; VOICE_BYTES]; VOICE_FRAMES];
        for slot in out.iter_mut() {
            *slot = self.queue.pop_front().unwrap_or(SILENCE_IMBE);
        }
        out
    }

    fn next_unit(&mut self) {
        match self.state {
            TxState::Idle | TxState::Done => {}
            TxState::Preamble => {
                let syms = modem::bytes_to_symbols(&[PREAMBLE_BYTE; PREAMBLE_BYTES]);
                self.shaper.push_slice(&syms);
                self.state = TxState::Ldu1;
            }
            TxState::Ldu1 => {
                let voice = self.take_frames();
                let bytes = ldu::build_ldu1(&self.cfg, &voice);
                self.shaper.push_slice(&modem::bytes_to_symbols(&bytes));
                self.state = TxState::Ldu2;
            }
            TxState::Ldu2 => {
                let voice = self.take_frames();
                let bytes = ldu::build_ldu2(&self.cfg, &voice);
                self.shaper.push_slice(&modem::bytes_to_symbols(&bytes));
                self.state = TxState::Ldu1;
            }
            TxState::Terminator => {
                let bytes = ldu::build_tdu(&self.cfg);
                self.shaper.push_slice(&modem::bytes_to_symbols(&bytes));
                self.state = TxState::Done;
            }
        }
        self.status.queued = self.queue.len();
    }
}

impl Transmitter for P25Transmitter {
    fn key(&mut self, on: bool) {
        if on && !self.keyed {
            self.keyed = true;
            self.shaper.reset();
            self.queue.clear();
            self.state = TxState::Preamble;
            self.status = TxStatus {
                keyed: true,
                ..TxStatus::default()
            };
        } else if !on && self.keyed {
            self.keyed = false;
            self.status.keyed = false;
            self.state = TxState::Terminator;
        }
    }

    fn push(&mut self, payload: TxPayload) -> Result<(), DvError> {
        match payload {
            TxPayload::Voice(v) => {
                if v.bits as usize != 144 || v.codec != Codec::Imbe {
                    return Err(DvError::BadPayloadSize);
                }
                let mut f = [0u8; VOICE_BYTES];
                f.copy_from_slice(&v.data[..VOICE_BYTES]);
                if self.queue.len() >= 64 {
                    self.queue.pop_front();
                }
                self.queue.push_back(f);
                Ok(())
            }
            TxPayload::End => {
                self.state = TxState::Terminator;
                Ok(())
            }
            TxPayload::Header(h) => {
                if h.kind == dv8_core::event::HeaderKind::VoiceHeader {
                    if h.id != 0 {
                        self.cfg.dst = h.id;
                    }
                }
                Ok(())
            }
            TxPayload::Data { .. } => Err(DvError::Unsupported("P25 data modes not implemented")),
        }
    }

    fn pull(&mut self, out: &mut [f32]) -> usize {
        if !self.keyed && self.state == TxState::Idle {
            out.fill(0.0);
            return out.len();
        }
        let mut guard = 0;
        while self.shaper.ready() < out.len() as u64 + 40
            && !matches!(self.state, TxState::Done | TxState::Idle)
            && guard < 4
        {
            self.next_unit();
            guard += 1;
        }
        let n = self.shaper.pull(out);
        let scale = self.gain / 3.0;
        for s in &mut out[..n] {
            *s *= scale;
        }
        if n < out.len() {
            out[n..].fill(0.0);
        }
        self.status.samples_out += n as u64;
        self.status.queued = self.queue.len();
        out.len()
    }

    fn is_idle(&self) -> bool {
        matches!(self.state, TxState::Idle)
            || (matches!(self.state, TxState::Done) && self.shaper.ready() == 0)
    }

    fn status(&self) -> TxStatus {
        self.status
    }

    fn reset(&mut self) {
        self.shaper.reset();
        self.queue.clear();
        self.state = TxState::Idle;
        self.keyed = false;
        self.status = TxStatus::default();
    }
}

impl P25Transmitter {
    /// Mode of this transmitter.
    pub const fn mode(&self) -> DvMode {
        DvMode::P25
    }
}
