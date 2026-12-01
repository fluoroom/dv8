//! M17 transmitter: payloads in, modulator audio out.

use std::collections::VecDeque;

use dv8_core::dsp::{rrc, shaper::StreamShaper};
use dv8_core::event::{Callsign, DvMode, HeaderKind, TxPayload, TxStatus};
use dv8_core::{DvError, Transmitter};

use crate::consts::*;
use crate::frame;
use crate::lsf::Lsf;

/// Transmitter configuration: everything that goes into the LSF.
#[derive(Debug, Clone, Copy)]
pub struct M17Config {
    /// Source callsign.
    pub src: Callsign,
    /// Destination callsign (or `@ALL`).
    pub dst: Callsign,
    /// TYPE field. `0x0005` = stream, 3200 voice, no encryption.
    pub type_: u16,
    /// 14-byte META field.
    pub meta: [u8; 14],
}

impl Default for M17Config {
    fn default() -> Self {
        Self {
            src: Callsign::new("N0CALL").unwrap(),
            dst: Callsign::new("@ALL").unwrap(),
            type_: 0x0005,
            meta: [0; 14],
        }
    }
}

impl M17Config {
    /// Build the LSF described by this configuration.
    pub fn lsf(&self) -> Lsf {
        Lsf {
            dst: self.dst,
            src: self.src,
            type_: self.type_,
            meta: self.meta,
        }
    }

    /// Configure a text META block.
    pub fn with_text(mut self, text: &str) -> Self {
        let l = Lsf::with_text(self.dst, self.src, self.type_, text);
        self.meta = l.meta;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TxState {
    Idle,
    Preamble,
    Lsf,
    Stream,
    Eot,
    Done,
}

/// Streaming M17 transmitter.
pub struct M17Transmitter {
    cfg: M17Config,
    shaper: StreamShaper,
    gain: f32,
    state: TxState,
    lsf_bytes: [u8; 30],
    queue: VecDeque<[u8; 16]>,
    half: Option<[u8; 8]>,
    fn_: u16,
    lich_cnt: u8,
    eos_pending: bool,
    keyed: bool,
    status: TxStatus,
}

impl M17Transmitter {
    /// Create a transmitter with default gain 0.5 full scale.
    pub fn new(cfg: M17Config) -> Self {
        let taps = rrc::taps(0.5, SPS, 8);
        Self {
            cfg,
            shaper: StreamShaper::new(taps, SPS),
            gain: 0.5,
            state: TxState::Idle,
            lsf_bytes: cfg.lsf().to_bytes(),
            queue: VecDeque::with_capacity(32),
            half: None,
            fn_: 0,
            lich_cnt: 0,
            eos_pending: false,
            keyed: false,
            status: TxStatus::default(),
        }
    }

    /// Replace the configuration (takes effect at the next key-up).
    pub fn set_config(&mut self, cfg: M17Config) {
        self.cfg = cfg;
        self.lsf_bytes = cfg.lsf().to_bytes();
    }

    /// Current configuration.
    pub fn config(&self) -> M17Config {
        self.cfg
    }

    /// Set the peak audio amplitude of an outer symbol (0..1).
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain.clamp(0.0, 1.0);
    }

    /// Audio amplitude of an outer symbol.
    pub fn gain(&self) -> f32 {
        self.gain
    }

    fn push_symbols(&mut self, syms: Vec<f32>) {
        self.shaper.push_slice(&syms);
    }

    /// Generate exactly one 40 ms frame of symbols and queue them.
    fn next_unit(&mut self) {
        match self.state {
            TxState::Idle | TxState::Done => {}
            TxState::Preamble => {
                self.push_symbols(frame::preamble_symbols());
                self.state = TxState::Lsf;
            }
            TxState::Lsf => {
                let syms = frame::frame_symbols(&frame::encode_lsf(&self.cfg.lsf()));
                self.push_symbols(syms);
                self.state = TxState::Stream;
            }
            TxState::Stream => {
                let payload = self.queue.pop_front().unwrap_or([0u8; 16]);
                let mut fn_ = self.fn_ & 0x7FFF;
                if self.eos_pending {
                    fn_ |= 0x8000;
                }
                let frame_bytes =
                    frame::encode_stream(&self.lsf_bytes, self.lich_cnt, fn_, &payload);
                self.push_symbols(frame::frame_symbols(&frame_bytes));
                self.fn_ = (self.fn_ + 1) & 0x7FFF;
                self.lich_cnt = (self.lich_cnt + 1) % 6;
                if self.eos_pending {
                    self.eos_pending = false;
                    self.state = TxState::Eot;
                }
            }
            TxState::Eot => {
                self.push_symbols(frame::eot_symbols());
                self.state = TxState::Done;
            }
        }
        self.status.queued = self.queue.len();
    }
}

impl Transmitter for M17Transmitter {
    fn key(&mut self, on: bool) {
        if on && !self.keyed {
            self.keyed = true;
            self.shaper.reset();
            self.state = TxState::Preamble;
            self.lsf_bytes = self.cfg.lsf().to_bytes();
            self.fn_ = 0;
            self.lich_cnt = 0;
            self.eos_pending = false;
            self.half = None;
            self.queue.clear();
            self.status = TxStatus {
                keyed: true,
                ..TxStatus::default()
            };
        } else if !on && self.keyed {
            self.keyed = false;
            if self.state != TxState::Idle {
                self.state = TxState::Eot;
            }
            self.status.keyed = false;
        }
    }

    fn push(&mut self, payload: TxPayload) -> Result<(), DvError> {
        match payload {
            TxPayload::Voice(v) => {
                if v.bits as usize == 128 {
                    if self.queue.len() >= 32 {
                        self.queue.pop_front();
                    }
                    let mut data = [0u8; 16];
                    data.copy_from_slice(&v.data[..16]);
                    self.queue.push_back(data);
                } else if v.bits as usize == 64 {
                    let mut half = [0u8; 8];
                    half.copy_from_slice(&v.data[..8]);
                    if let Some(first) = self.half.take() {
                        let mut full = [0u8; 16];
                        full[..8].copy_from_slice(&first);
                        full[8..].copy_from_slice(&half);
                        if self.queue.len() >= 32 {
                            self.queue.pop_front();
                        }
                        self.queue.push_back(full);
                    } else {
                        self.half = Some(half);
                    }
                } else {
                    return Err(DvError::BadPayloadSize);
                }
                Ok(())
            }
            TxPayload::Header(h) => {
                if h.kind == HeaderKind::LinkSetup || h.kind == HeaderKind::VoiceHeader {
                    if !h.src.is_empty() {
                        self.cfg.src = h.src;
                    }
                    if !h.dst.is_empty() {
                        self.cfg.dst = h.dst;
                    }
                    self.lsf_bytes = self.cfg.lsf().to_bytes();
                }
                Ok(())
            }
            TxPayload::Data { bits, data, .. } => {
                if bits as usize <= 128 {
                    let mut v = dv8_core::event::VoiceFrame::empty(
                        DvMode::M17,
                        dv8_core::event::Codec::Raw,
                    );
                    v.data[..16].copy_from_slice(&data[..16]);
                    v.bits = bits;
                    self.push(TxPayload::Voice(v))
                } else {
                    Err(DvError::PayloadTooLarge)
                }
            }
            TxPayload::End => {
                self.eos_pending = true;
                Ok(())
            }
        }
    }

    fn pull(&mut self, out: &mut [f32]) -> usize {
        if !self.keyed && self.state == TxState::Idle {
            out.fill(0.0);
            return out.len();
        }
        let mut guard = 0;
        while self.shaper.ready() < out.len() as u64
            && !matches!(self.state, TxState::Done | TxState::Idle)
            && guard < 16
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
        self.half = None;
        self.state = TxState::Idle;
        self.keyed = false;
        self.fn_ = 0;
        self.lich_cnt = 0;
        self.eos_pending = false;
        self.status = TxStatus::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FRAME_SAMPLES;
    use dv8_core::event::{Codec, RxEvent, VoiceFrame};
    use dv8_core::Receiver;

    #[test]
    fn transmits_preamble_and_lsf() {
        let mut tx = M17Transmitter::new(M17Config::default());
        tx.set_gain(0.5);
        tx.key(true);
        let mut audio = vec![0.0f32; FRAME_SAMPLES * 2];
        tx.pull(&mut audio);
        let peak = audio.iter().cloned().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(peak > 0.3 && peak < 0.85, "peak {peak}");
        // Two frames are preamble + LSF; the second half must not be silent.
        let energy: f32 = audio[FRAME_SAMPLES..].iter().map(|x| x * x).sum();
        assert!(energy > 1.0);
    }

    #[test]
    fn loopback_voice_frame() {
        let cfg = M17Config {
            src: Callsign::new("N0CALL").unwrap(),
            dst: Callsign::new("M17-REF").unwrap(),
            type_: 0x0005,
            meta: [0; 14],
        };
        let mut tx = M17Transmitter::new(cfg);
        tx.set_gain(0.5);
        let mut rx = crate::M17Receiver::new();
        tx.key(true);

        let payload: [u8; 16] = core::array::from_fn(|i| (i as u8).wrapping_mul(7));
        let mut frame = VoiceFrame::empty(DvMode::M17, Codec::Codec2_3200);
        frame.bits = 128;
        frame.data[..16].copy_from_slice(&payload);
        tx.push(TxPayload::Voice(frame)).unwrap();

        let mut events = Vec::new();
        let mut audio = vec![0.0f32; 480];
        let mut voices = 0;
        // 3 s of audio is enough for preamble, LSF and several stream frames.
        for _ in 0..300 {
            tx.pull(&mut audio);
            rx.process(&audio, &mut events);
            voices += events
                .iter()
                .filter(|e| matches!(e, RxEvent::Voice(_)))
                .count();
            events.clear();
        }
        assert!(voices > 0, "no voice frames decoded");
    }
}
