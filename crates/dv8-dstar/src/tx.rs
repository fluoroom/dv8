//! D-STAR transmitter.

use std::collections::VecDeque;

use dv8_core::dsp::{gaussian, shaper::StreamShaper};
use dv8_core::event::{DvMode, HeaderKind, TxPayload, TxStatus};
use dv8_core::{DvError, Transmitter};

use crate::consts::*;
use crate::frame;
use crate::header::Header;
use crate::{bytes_to_bits, SPS, SUPERFRAME};

/// Transmitter configuration.
#[derive(Debug, Clone, Copy)]
pub struct DStarConfig {
    /// Header (callsigns) sent at the start of every over.
    pub header: Header,
}

impl Default for DStarConfig {
    fn default() -> Self {
        Self {
            header: Header::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TxState {
    Idle,
    Preamble,
    Header,
    Voice,
    Eot,
    Done,
}

/// Streaming D-STAR transmitter.
pub struct DStarTransmitter {
    cfg: DStarConfig,
    shaper: StreamShaper,
    gain: f32,
    state: TxState,
    queue: VecDeque<[u8; 9]>,
    frame_idx: usize,
    keyed: bool,
    status: TxStatus,
}

impl DStarTransmitter {
    /// Create a transmitter with default gain 0.5.
    pub fn new(cfg: DStarConfig) -> Self {
        let taps = gaussian::taps(0.5, SPS, 4);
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

    /// Replace configuration.
    pub fn set_config(&mut self, cfg: DStarConfig) {
        self.cfg = cfg;
    }

    /// Current configuration.
    pub fn config(&self) -> DStarConfig {
        self.cfg
    }

    /// Set the peak audio amplitude of a symbol (0..1).
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 1.0);
    }

    /// Audio amplitude of a symbol.
    pub fn gain(&self) -> f32 {
        self.gain
    }

    fn push_bits(&mut self, bits: &[u8]) {
        for &b in bits {
            self.shaper.push(BIT_TO_SYMBOL[(b & 1) as usize]);
        }
    }

    fn push_bytes(&mut self, bytes: &[u8]) {
        self.push_bits(&bytes_to_bits(bytes));
    }

    fn next_segment(&mut self) {
        match self.state {
            TxState::Idle | TxState::Done => {}
            TxState::Preamble => {
                let preamble = vec![PREAMBLE_BYTE; PREAMBLE_BYTES];
                self.push_bytes(&preamble);
                self.state = TxState::Header;
            }
            TxState::Header => {
                let burst = self.cfg.header.encode_burst();
                self.push_bytes(&burst);
                self.state = TxState::Voice;
            }
            TxState::Voice => {
                let voice = self.queue.pop_front().unwrap_or(NULL_AMBE);
                let idx = self.frame_idx % SUPERFRAME;
                let slow = if idx == 0 {
                    DATA_SYNC_BYTES
                } else {
                    frame::filler_slow()
                };
                let f = frame::voice_frame(&voice, &slow);
                self.push_bytes(&f);
                self.frame_idx += 1;
            }
            TxState::Eot => {
                self.push_bytes(&frame::eot_bytes());
                self.state = TxState::Done;
            }
        }
        self.status.queued = self.queue.len();
    }
}

impl Transmitter for DStarTransmitter {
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
            self.state = TxState::Eot;
            self.status.keyed = false;
        }
    }

    fn push(&mut self, payload: TxPayload) -> Result<(), DvError> {
        match payload {
            TxPayload::Voice(v) => match v.bits {
                72 => {
                    let mut frame = [0u8; 9];
                    frame.copy_from_slice(&v.data[..9]);
                    if self.queue.len() >= 64 {
                        self.queue.pop_front();
                    }
                    self.queue.push_back(frame);
                    Ok(())
                }
                _ => Err(DvError::BadPayloadSize),
            },
            TxPayload::Header(h) => {
                if h.kind == HeaderKind::VoiceHeader {
                    let mut header = self.cfg.header;
                    if !h.src.is_empty() {
                        let src = h.src.as_bytes();
                        header.mycall1 = pad8(src);
                    }
                    if !h.dst.is_empty() {
                        let dst = h.dst.as_bytes();
                        header.urcall = pad8(dst);
                    }
                    self.cfg.header = header;
                }
                Ok(())
            }
            TxPayload::End => {
                self.state = TxState::Eot;
                Ok(())
            }
            TxPayload::Data { .. } => Err(DvError::Unsupported("D-STAR data not implemented")),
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
            && guard < 64
        {
            self.next_segment();
            guard += 1;
        }
        let n = self.shaper.pull(out);
        for s in &mut out[..n] {
            *s *= self.gain;
        }
        if n < out.len() {
            out[n..].fill(0.0);
        }
        self.status.samples_out += n as u64;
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

fn pad8(src: &[u8]) -> [u8; 8] {
    let mut out = [b' '; 8];
    let n = src.len().min(8);
    out[..n].copy_from_slice(&src[..n]);
    out
}

/// Build a `VoiceFrame` carrying one 72-bit D-STAR AMBE codeword.
pub fn ambe_frame(seq: u32, data: &[u8; 9]) -> dv8_core::event::VoiceFrame {
    let mut frame = dv8_core::event::VoiceFrame::empty(DvMode::DStar, dv8_core::Codec::Ambe72);
    frame.bits = 72;
    frame.seq = seq;
    frame.data[..9].copy_from_slice(data);
    frame
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DStarReceiver;
    use dv8_core::Receiver;

    #[test]
    fn loopback_header_and_voice() {
        let mut tx = DStarTransmitter::new(DStarConfig::default());
        let mut rx = DStarReceiver::new();
        tx.key(true);
        let mut frame = dv8_core::event::VoiceFrame::empty(DvMode::DStar, dv8_core::Codec::Ambe72);
        frame.bits = 72;
        frame.data[..9].copy_from_slice(&[0x12; 9]);
        tx.push(TxPayload::Voice(frame)).unwrap();

        let mut events = Vec::new();
        let mut audio = vec![0.0f32; 960];
        let mut headers = 0;
        let mut voices = 0;
        for _ in 0..300 {
            tx.pull(&mut audio);
            rx.process(&audio, &mut events);
            headers += events
                .iter()
                .filter(|e| matches!(e, dv8_core::RxEvent::Header(_)))
                .count();
            voices += events
                .iter()
                .filter(|e| matches!(e, dv8_core::RxEvent::Voice(_)))
                .count();
            events.clear();
        }
        assert!(headers > 0, "no header decoded");
        assert!(voices > 0, "no voice decoded");
    }
}
