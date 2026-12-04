//! # dv8-scan
//!
//! Automatic RX mode detection. The same 48 kHz discriminator audio is fed to
//! all five mode receivers; their sync/FEC/header events score each mode, and
//! the scanner locks onto the leading one. Once locked it forwards only that
//! mode's events, while still feeding every receiver so a mode change is
//! noticed.
//!
//! This is deliberately above the mode crates: no mode knows about the scanner,
//! and a new mode only needs a receiver plus a score weight.

#![forbid(unsafe_code)]

use dv8_core::event::{DvMode, RxEvent};
use dv8_core::Receiver;
use dv8_dmr::DmrReceiver;
use dv8_dstar::DStarReceiver;
use dv8_m17::M17Receiver;
use dv8_p25::P25Receiver;
use dv8_ysf::YsfReceiver;

const MODES: [DvMode; 5] = [
    DvMode::M17,
    DvMode::Dmr,
    DvMode::DStar,
    DvMode::Ysf,
    DvMode::P25,
];

fn index(mode: DvMode) -> usize {
    match mode {
        DvMode::M17 => 0,
        DvMode::Dmr => 1,
        DvMode::DStar => 2,
        DvMode::Ysf => 3,
        DvMode::P25 => 4,
    }
}

/// Live scanner state.
#[derive(Debug, Clone)]
pub struct ScanStatus {
    /// Currently selected mode, if any.
    pub detected: Option<DvMode>,
    /// Per-mode confidence scores, in `M17, DMR, D-STAR, YSF, P25` order.
    pub scores: [f32; 5],
    /// Events seen per mode, in the same order (diagnostics).
    pub events: [u32; 5],
    /// Total event weight per mode, in the same order (diagnostics).
    pub weighted: [f32; 5],
}

/// Multi-mode receiver bank and detector.
pub struct ModeScanner {
    m17: M17Receiver,
    dmr: DmrReceiver,
    dstar: DStarReceiver,
    ysf: YsfReceiver,
    p25: P25Receiver,
    scores: [f32; 5],
    counts: [u32; 5],
    weighted: [f32; 5],
    m17_valid: bool,
    locked: Option<DvMode>,
    since_lock: u32,
}

impl Default for ModeScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl ModeScanner {
    pub fn new() -> Self {
        Self {
            m17: M17Receiver::new(),
            dmr: DmrReceiver::new(),
            dstar: DStarReceiver::new(),
            ysf: YsfReceiver::new(),
            p25: P25Receiver::new(),
            scores: [0.0; 5],
            counts: [0; 5],
            weighted: [0.0; 5],
            m17_valid: false,
            locked: None,
            since_lock: 0,
        }
    }

    /// Selected mode.
    pub fn detected(&self) -> Option<DvMode> {
        self.locked
    }

    pub fn status(&self) -> ScanStatus {
        ScanStatus {
            detected: self.locked,
            scores: self.scores,
            events: self.counts,
            weighted: self.weighted,
        }
    }

    pub fn reset(&mut self) {
        self.m17.reset();
        self.dmr.reset();
        self.dstar.reset();
        self.ysf.reset();
        self.p25.reset();
        self.scores = [0.0; 5];
        self.counts = [0; 5];
        self.weighted = [0.0; 5];
        self.m17_valid = false;
        self.locked = None;
        self.since_lock = 0;
    }

    /// Feed 48 kHz discriminator audio and return the selected mode's events.
    pub fn process(&mut self, input: &[f32]) -> Vec<RxEvent> {
        let mut events: [Vec<RxEvent>; 5] = std::array::from_fn(|_| Vec::new());
        self.m17.process(input, &mut events[0]);
        self.dmr.process(input, &mut events[1]);
        self.dstar.process(input, &mut events[2]);
        self.ysf.process(input, &mut events[3]);
        self.p25.process(input, &mut events[4]);

        for score in &mut self.scores {
            *score *= 0.995;
        }
        for (i, evs) in events.iter().enumerate() {
            self.counts[i] = self.counts[i].saturating_add(evs.len() as u32);
            for e in evs {
                if let RxEvent::Header(h) = e {
                    if h.mode == DvMode::M17 {
                        self.m17_valid = true;
                    }
                }
                // M17 has no CRC on stream frames and its 16-bit sync fires
                // constantly on discriminator noise. Do not score M17 voice
                // until a CRC-valid LSF header has proved the mode is real;
                // syncs stay at a low weight so a real M17 carrier still
                // acquires.
                let w =
                    if i == index(DvMode::M17) && !self.m17_valid && matches!(e, RxEvent::Voice(_))
                    {
                        0.0
                    } else {
                        weight(e)
                    };
                self.scores[i] += w;
                self.weighted[i] += w;
            }
        }

        let mut best = 0usize;
        let mut second = 0.0f32;
        for (i, &s) in self.scores.iter().enumerate() {
            if s > self.scores[best] {
                second = self.scores[best];
                best = i;
            } else if i != best && s > second {
                second = s;
            }
        }
        let best_score = self.scores[best];
        let best_mode = MODES[best];

        match self.locked {
            None => {
                if best_score > 4.0 && best_score > second + 2.0 {
                    self.locked = Some(best_mode);
                    self.since_lock = 0;
                }
            }
            Some(current) => {
                self.since_lock = self.since_lock.saturating_add(1);
                if best_mode != current && best_score > self.scores[index(current)] + 4.0 {
                    self.locked = Some(best_mode);
                    self.since_lock = 0;
                } else if self.scores[index(current)] < 0.5 && self.since_lock > 250 {
                    self.locked = None;
                }
            }
        }

        let Some(selected) = self.locked else {
            return Vec::new();
        };
        std::mem::take(&mut events[index(selected)])
    }

    /// Per-mode status for a UI.
    pub fn receiver_status(&self, mode: DvMode) -> dv8_core::event::RxStatus {
        match mode {
            DvMode::M17 => self.m17.status(),
            DvMode::Dmr => self.dmr.status(),
            DvMode::DStar => self.dstar.status(),
            DvMode::Ysf => self.ysf.status(),
            DvMode::P25 => self.p25.status(),
        }
    }
}

fn weight(e: &RxEvent) -> f32 {
    match e {
        // Validated headers are the strong evidence; voice/sync are common
        // enough to appear spuriously in the wrong receiver. Sync length is
        // very different: DMR correlates 48 bits, M17 only 16. Real noise
        // produces M17 syncs continuously and used to outrank a live DMR
        // repeater; weight the longer, stronger sync much higher.
        RxEvent::Sync(s) => match s.mode {
            DvMode::M17 => 0.05,
            DvMode::Dmr => 0.5,
            _ => 0.2,
        },
        // M17's 16-bit sync is the weakest of the five; require more evidence
        // before letting it outrank the structured headers.
        RxEvent::Header(h) => {
            if h.mode == DvMode::M17 {
                3.0
            } else {
                10.0
            }
        }
        RxEvent::Data { .. } => 0.0,
        RxEvent::Voice(v) => {
            if v.mode == DvMode::M17 {
                0.02
            } else {
                0.05
            }
        }
        RxEvent::End { .. } => 0.5,
        RxEvent::FrameError { .. } => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dv8_core::event::{Codec, TxPayload, VoiceFrame};
    use dv8_core::Transmitter;
    use dv8_dmr::{DmrConfig, DmrTransmitter};
    use dv8_p25::{P25Config, P25Transmitter};
    use dv8_ysf::{YsfConfig, YsfTransmitter};

    const SILENCE_DMR: [u8; 9] = [0xB9, 0xE8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2A, 0x6B];
    const SILENCE_DSTAR: [u8; 9] = [0x9E, 0x8D, 0x32, 0x88, 0x26, 0x1A, 0x3F, 0x61, 0xE8];
    const SILENCE_IMBE: [u8; 18] = [
        0x14, 0x33, 0xF9, 0xC8, 0x02, 0xCC, 0x7C, 0x3B, 0x51, 0x4B, 0x00, 0xB6, 0xAA, 0xE9, 0xBF,
        0xA2, 0x89, 0xED,
    ];

    fn feed(scanner: &mut ModeScanner, audio: &[f32]) {
        for chunk in audio.chunks(960) {
            let _ = scanner.process(chunk);
        }
    }

    fn make_audio(mode: DvMode, seconds: f32) -> Vec<f32> {
        let blocks = (seconds * 50.0) as usize;
        let mut out = Vec::with_capacity(blocks * 960);
        let mut chunk = vec![0.0f32; 960];
        match mode {
            DvMode::M17 => {
                let mut tx = dv8_m17::M17Transmitter::new(dv8_m17::M17Config::default());
                tx.key(true);
                for _ in 0..blocks {
                    tx.pull(&mut chunk);
                    out.extend_from_slice(&chunk);
                }
            }
            DvMode::Dmr => {
                let mut tx = DmrTransmitter::new(DmrConfig::default());
                tx.key(true);
                for _ in 0..blocks {
                    let mut v = VoiceFrame::empty(DvMode::Dmr, Codec::Ambe72);
                    v.bits = 72;
                    v.data[..9].copy_from_slice(&SILENCE_DMR);
                    let _ = tx.push(TxPayload::Voice(v));
                    tx.pull(&mut chunk);
                    out.extend_from_slice(&chunk);
                }
            }
            DvMode::DStar => {
                let mut tx = dv8_dstar::DStarTransmitter::new(dv8_dstar::DStarConfig::default());
                tx.key(true);
                for _ in 0..blocks {
                    let mut v = VoiceFrame::empty(DvMode::DStar, Codec::Ambe72);
                    v.bits = 72;
                    v.data[..9].copy_from_slice(&SILENCE_DSTAR);
                    let _ = tx.push(TxPayload::Voice(v));
                    tx.pull(&mut chunk);
                    out.extend_from_slice(&chunk);
                }
            }
            DvMode::Ysf => {
                let mut tx = YsfTransmitter::new(YsfConfig::default());
                tx.key(true);
                for _ in 0..blocks {
                    let mut v = VoiceFrame::empty(DvMode::Ysf, Codec::Ambe72);
                    v.bits = 72;
                    v.data[..9].copy_from_slice(&SILENCE_DMR);
                    let _ = tx.push(TxPayload::Voice(v));
                    tx.pull(&mut chunk);
                    out.extend_from_slice(&chunk);
                }
            }
            DvMode::P25 => {
                let mut tx = P25Transmitter::new(P25Config::default());
                tx.key(true);
                for _ in 0..blocks {
                    let mut v = VoiceFrame::empty(DvMode::P25, Codec::Imbe);
                    v.bits = 144;
                    v.data[..18].copy_from_slice(&SILENCE_IMBE);
                    let _ = tx.push(TxPayload::Voice(v));
                    tx.pull(&mut chunk);
                    out.extend_from_slice(&chunk);
                }
            }
        }
        out
    }

    #[test]
    fn locks_each_mode() {
        for mode in MODES {
            let audio = make_audio(mode, 3.0);
            let mut scanner = ModeScanner::new();
            feed(&mut scanner, &audio);
            assert_eq!(
                scanner.detected(),
                Some(mode),
                "scores {:?}",
                scanner.status()
            );
        }
    }
}
