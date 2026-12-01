//! DMR transmitter: call control and voice bursts into modulator audio.

use std::collections::VecDeque;

use dv8_core::dsp::{rrc, shaper::StreamShaper};
use dv8_core::event::{Callsign, DvMode, HeaderKind, TxPayload, TxStatus, VoiceFrame};
use dv8_core::{Codec, DvError, Transmitter};

use crate::burst;
use crate::consts::*;
use crate::lc::Lc;

/// Transmitter configuration.
#[derive(Debug, Clone, Copy)]
pub struct DmrConfig {
    /// Colour code 0..15.
    pub color_code: u8,
    /// Timeslot, 1 or 2.
    pub slot: u8,
    /// Source radio ID (24-bit).
    pub src_id: u32,
    /// Destination talkgroup or radio ID (24-bit).
    pub dst_id: u32,
    /// True for unit-to-unit (private) calls, false for group calls.
    pub unit_to_unit: bool,
}

impl Default for DmrConfig {
    fn default() -> Self {
        Self {
            color_code: 1,
            slot: 1,
            src_id: 1,
            dst_id: 1,
            unit_to_unit: false,
        }
    }
}

impl DmrConfig {
    fn lc(&self) -> Lc {
        let mut lc = Lc::group_voice(self.dst_id, self.src_id);
        if self.unit_to_unit {
            lc.flco = 0x03;
        }
        lc
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TxState {
    Idle,
    Header,
    HeaderRepeat,
    Voice,
    Terminator,
    Done,
}

/// Streaming DMR transmitter (subscriber/simplex bursts).
pub struct DmrTransmitter {
    cfg: DmrConfig,
    shaper: StreamShaper,
    gain: f32,
    state: TxState,
    queue: VecDeque<[u8; 9]>,
    keyed: bool,
    status: TxStatus,
    seq: u32,
}

impl DmrTransmitter {
    /// Create a transmitter with default gain 0.5.
    pub fn new(cfg: DmrConfig) -> Self {
        let taps = rrc::taps(0.2, SPS, 8);
        Self {
            cfg,
            shaper: StreamShaper::new(taps, SPS),
            gain: 0.5,
            state: TxState::Idle,
            queue: VecDeque::with_capacity(64),
            keyed: false,
            status: TxStatus::default(),
            seq: 0,
        }
    }

    /// Replace configuration (applies at the next key-up).
    pub fn set_config(&mut self, cfg: DmrConfig) {
        self.cfg = cfg;
    }

    /// Current configuration.
    pub fn config(&self) -> DmrConfig {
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

    fn push_unit(&mut self) {
        let burst = match self.state {
            TxState::Idle | TxState::Done => return,
            TxState::Header => {
                let lc = self.cfg.lc();
                self.state = TxState::HeaderRepeat;
                burst::voice_lc_header(&lc, self.cfg.color_code)
            }
            TxState::HeaderRepeat => {
                let lc = self.cfg.lc();
                self.state = TxState::Voice;
                burst::voice_lc_header(&lc, self.cfg.color_code)
            }
            TxState::Voice => {
                let mut vf = [[0u8; 9]; 3];
                for slot in vf.iter_mut() {
                    *slot = self.queue.pop_front().unwrap_or(SILENCE_AMBE);
                }
                self.seq = self.seq.wrapping_add(3);
                burst::voice_burst(&vf, SYNC_MS_VOICE)
            }
            TxState::Terminator => {
                let lc = self.cfg.lc();
                self.state = TxState::Done;
                burst::terminator(&lc, self.cfg.color_code)
            }
        };

        // 132 burst symbols plus 12 symbols of guard = 144, then the silent
        // slot makes up the 60 ms frame.
        let mut unit = vec![0.0f32; 288];
        let start = if self.cfg.slot == 2 { 144 } else { 0 };
        let bits = crate::bytes_to_bits(&burst);
        for i in 0..BURST_SYMBOLS {
            let dibit = ((bits[2 * i] << 1) | bits[2 * i + 1]) as usize;
            unit[start + i] = DIBIT_TO_SYMBOL[dibit];
        }
        self.shaper.push_slice(&unit);
        self.status.queued = self.queue.len();
    }
}

impl Transmitter for DmrTransmitter {
    fn key(&mut self, on: bool) {
        if on && !self.keyed {
            self.keyed = true;
            self.shaper.reset();
            self.state = TxState::Header;
            self.queue.clear();
            self.seq = 0;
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
                49 => Err(DvError::Unsupported(
                    "raw 49-bit AMBE needs FEC; supply 72-bit codewords",
                )),
                _ => Err(DvError::BadPayloadSize),
            },
            TxPayload::End => {
                self.state = TxState::Terminator;
                Ok(())
            }
            TxPayload::Header(h) => {
                if h.kind == HeaderKind::VoiceHeader {
                    if h.id != 0 {
                        self.cfg.dst_id = h.id;
                    }
                }
                Ok(())
            }
            TxPayload::Data { .. } => Err(DvError::Unsupported("DMR CSBK/UDT not implemented")),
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
            self.push_unit();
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
        self.seq = 0;
        self.status = TxStatus::default();
    }
}

/// Build a `VoiceFrame` carrying a 72-bit AMBE codeword.
pub fn ambe_frame(seq: u32, data: &[u8; 9]) -> VoiceFrame {
    let mut frame = VoiceFrame::empty(DvMode::Dmr, Codec::Ambe72);
    frame.bits = 72;
    frame.seq = seq;
    frame.data[..9].copy_from_slice(data);
    frame
}

/// Numeric DMR ID as a callsign-like string.
pub fn id_callsign(id: u32) -> Callsign {
    let mut buf = [0u8; 12];
    let s = format!("{id}");
    let n = s.len().min(buf.len());
    buf[..n].copy_from_slice(&s.as_bytes()[..n]);
    Callsign::from_bytes(&buf[..n])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DmrReceiver;
    use dv8_core::Receiver;

    #[test]
    fn loopback_header_and_voice() {
        let cfg = DmrConfig {
            color_code: 1,
            slot: 1,
            src_id: 0x1234,
            dst_id: 0x56,
            unit_to_unit: false,
        };
        let mut tx = DmrTransmitter::new(cfg);
        let mut rx = DmrReceiver::new();
        tx.key(true);
        let mut frame = VoiceFrame::empty(DvMode::Dmr, Codec::Ambe72);
        frame.bits = 72;
        frame.data[..9].copy_from_slice(&[0x11; 9]);
        tx.push(TxPayload::Voice(frame)).unwrap();

        let mut events = Vec::new();
        let mut audio = vec![0.0f32; 2880];
        let mut headers = 0;
        let mut voices = 0;

        for _ in 0..30 {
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

    use dv8_core::event::RxEvent;
}
