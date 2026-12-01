//! YSF/C4FM transmitter.

use std::collections::VecDeque;

use dv8_core::dsp::{rrc, shaper::StreamShaper};
use dv8_core::event::{DvMode, HeaderKind, TxPayload, TxStatus};
use dv8_core::{Callsign, DvError, Transmitter};

use crate::consts::*;
use crate::csd::Csd;
use crate::fich::Fich;
use crate::frame;

/// Transmitter configuration.
#[derive(Debug, Clone, Copy)]
pub struct YsfConfig {
    /// Source callsign (10 characters used).
    pub src: Callsign,
    /// Destination callsign (10 characters used).
    pub dst: Callsign,
    /// DG-ID (0..127).
    pub dgid: u8,
}

impl Default for YsfConfig {
    fn default() -> Self {
        Self {
            src: Callsign::new("N0CALL").unwrap(),
            dst: Callsign::new("ALL").unwrap(),
            dgid: 0,
        }
    }
}

impl YsfConfig {
    fn csd1(&self) -> Csd {
        Csd::new(self.dst.as_str(), self.src.as_str())
    }

    fn csd2(&self) -> Csd {
        Csd::new("", "")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TxState {
    Idle,
    Preamble,
    Header,
    Voice,
    Terminator,
    Done,
}

/// Streaming YSF transmitter (V/D Mode 1, high deviation).
pub struct YsfTransmitter {
    cfg: YsfConfig,
    shaper: StreamShaper,
    gain: f32,
    state: TxState,
    queue: VecDeque<[u8; 9]>,
    frame_idx: u32,
    keyed: bool,
    status: TxStatus,
}

impl YsfTransmitter {
    /// Create a transmitter with default gain 0.5.
    pub fn new(cfg: YsfConfig) -> Self {
        let taps = rrc::taps(0.2, SPS, 8);
        Self {
            cfg,
            shaper: StreamShaper::new(taps, SPS),
            gain: 0.5,
            state: TxState::Idle,
            queue: VecDeque::with_capacity(64),
            frame_idx: 0,
            keyed: false,
            status: TxStatus::default(),
        }
    }

    /// Replace configuration (takes effect at the next key-up).
    pub fn set_config(&mut self, cfg: YsfConfig) {
        self.cfg = cfg;
    }

    /// Current configuration.
    pub fn config(&self) -> YsfConfig {
        self.cfg
    }

    /// Peak audio amplitude of an outer symbol (0..1).
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 1.0);
    }

    /// Audio amplitude of an outer symbol.
    pub fn gain(&self) -> f32 {
        self.gain
    }

    fn fich(&self, fi: u8) -> Fich {
        Fich {
            fi,
            cm: CM_GROUP1,
            bn: 0,
            bt: 0,
            fn_: 0,
            ft: 0,
            dt: DT_VD_MODE1,
            mr: MR_NOT_BUSY,
            dev: false,
            voip: false,
            dgid: self.cfg.dgid,
        }
    }

    fn next_unit(&mut self) {
        match self.state {
            TxState::Idle | TxState::Done => {}
            TxState::Preamble => {
                let syms = frame::preamble_symbols();
                self.shaper.push_slice(&syms);
                self.state = TxState::Header;
            }
            TxState::Header => {
                let csd1 = self.cfg.csd1();
                let csd2 = self.cfg.csd2();
                let f = frame::build_frame(
                    &self.fich(FI_HEADER),
                    &csd1.encode_block(),
                    &csd2.encode_block(),
                );
                self.shaper.push_slice(&frame::frame_symbols(&f));
                self.state = TxState::Voice;
            }
            TxState::Voice => {
                let mut frames = [[0u8; 9]; 5];
                for slot in frames.iter_mut() {
                    *slot = self.queue.pop_front().unwrap_or(SILENCE_AMBE);
                }
                let data = self.cfg.csd1().encode_block();
                let voice = frame::ambe_block(&frames);
                let f = frame::build_frame(&self.fich(FI_COMMUNICATIONS), &data, &voice);
                self.shaper.push_slice(&frame::frame_symbols(&f));
                self.frame_idx = self.frame_idx.wrapping_add(1);
            }
            TxState::Terminator => {
                let data = self.cfg.csd1().encode_block();
                let voice = self.cfg.csd2().encode_block();
                let f = frame::build_frame(&self.fich(FI_TERMINATOR), &data, &voice);
                self.shaper.push_slice(&frame::frame_symbols(&f));
                self.state = TxState::Done;
            }
        }
        self.status.queued = self.queue.len();
    }
}

impl Transmitter for YsfTransmitter {
    fn key(&mut self, on: bool) {
        if on && !self.keyed {
            self.keyed = true;
            self.shaper.reset();
            self.state = TxState::Preamble;
            self.frame_idx = 0;
            self.queue.clear();
            self.status = TxStatus {
                keyed: true,
                ..TxStatus::default()
            };
        } else if !on && self.keyed {
            self.keyed = false;
            self.state = TxState::Terminator;
            self.status.keyed = false;
        }
    }

    fn push(&mut self, payload: TxPayload) -> Result<(), DvError> {
        match payload {
            TxPayload::Voice(v) => {
                if v.bits as usize != 72 {
                    return Err(DvError::BadPayloadSize);
                }
                let mut f = [0u8; 9];
                f.copy_from_slice(&v.data[..9]);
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
                if h.kind == HeaderKind::VoiceHeader {
                    if !h.src.is_empty() {
                        self.cfg.src = h.src;
                    }
                    if !h.dst.is_empty() {
                        self.cfg.dst = h.dst;
                    }
                }
                Ok(())
            }
            TxPayload::Data { .. } => Err(DvError::Unsupported("YSF data modes not implemented")),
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
            && guard < 8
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
        self.frame_idx = 0;
        self.status = TxStatus::default();
    }
}

/// Build a voice frame event from a 72-bit AMBE codeword.
pub fn ambe_frame(seq: u32, data: &[u8; 9]) -> dv8_core::event::VoiceFrame {
    let mut f = dv8_core::event::VoiceFrame::empty(DvMode::Ysf, dv8_core::Codec::Ambe72);
    f.bits = 72;
    f.seq = seq;
    f.data[..9].copy_from_slice(data);
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv8_core::event::{Codec, RxEvent, VoiceFrame};
    use dv8_core::Receiver;

    #[test]
    fn loopback_header_and_voice() {
        let mut tx = YsfTransmitter::new(YsfConfig {
            src: Callsign::new("N0CALL").unwrap(),
            dst: Callsign::new("ALL").unwrap(),
            dgid: 3,
        });
        let mut rx = crate::YsfReceiver::new();
        tx.key(true);
        let mut events = Vec::new();
        let mut audio = vec![0.0f32; 960];
        let mut headers = 0;
        let mut voices = 0;
        for i in 0..400 {
            if i % 25 == 0 {
                let mut v = VoiceFrame::empty(DvMode::Ysf, Codec::Ambe72);
                v.bits = 72;
                v.data[..9].copy_from_slice(&SILENCE_AMBE);
                let _ = tx.push(TxPayload::Voice(v));
            }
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
        }
        assert!(headers > 0, "no header decoded");
        assert!(voices > 0, "no voice decoded");
    }
}
