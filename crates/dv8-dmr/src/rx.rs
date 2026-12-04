//! DMR receiver: discriminator audio in, decoded bursts out.

use std::collections::VecDeque;

use dv8_core::dsp::{rrc, RxFrontEnd};
use dv8_core::event::{
    Codec, DvMode, HeaderInfo, HeaderKind, RxEvent, RxStatus, SyncInfo, VoiceFrame,
};
use dv8_core::{Callsign, Receiver};

use crate::burst::{self, DataBurst};
use crate::consts::*;
use crate::tx::id_callsign;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Search,
    Right {
        left: [f32; 54],
        kind: SyncKind,
        count: usize,
        inverted: bool,
    },
}

/// Voice bursts in a real call arrive every 60 ms (288 symbols). A voice sync
/// that appears after a longer silence is usually a data burst whose sync
/// happens to correlate with the voice pattern; decoding it yields noise.
/// Requiring continuity drops those isolated false positives (a call is only
/// delayed by its first 60 ms burst).
const VOICE_CONTINUITY_SYMBOLS: u64 = 400;

/// DMR receiver.
pub struct DmrReceiver {
    front: RxFrontEnd,
    scratch: Vec<f32>,
    hist: VecDeque<f32>,
    phase: Phase,
    right: [f32; 54],
    sync_snapshot: [f32; 24],
    status: RxStatus,
    since_sync: u32,
    seq: u32,
    last_voice_pos: u64,
}

impl Default for DmrReceiver {
    fn default() -> Self {
        Self::new()
    }
}

impl DmrReceiver {
    /// Create a receiver configured for DMR.
    pub fn new() -> Self {
        let taps = rrc::taps(0.2, SPS, 8);
        let mut front = RxFrontEnd::new(taps, SPS);
        // DMR bursts are only 132 symbols long and start cold, so acquire
        // faster than the default tracking bandwidth.
        front.set_timing_gains(0.12, 0.0005);
        Self {
            front,
            scratch: Vec::with_capacity(4096),
            hist: VecDeque::with_capacity(96),
            phase: Phase::Search,
            right: [0.0; 54],
            sync_snapshot: [0.0; 24],
            status: RxStatus {
                mode: DvMode::Dmr,
                level_db: -120.0,
                ..RxStatus::default()
            },
            since_sync: 0,
            seq: 0,
            last_voice_pos: 0,
        }
    }

    fn on_symbol(&mut self, sym: f32, events: &mut Vec<RxEvent>) {
        self.since_sync = self.since_sync.saturating_add(1);
        if self.since_sync > 600 {
            self.status.synced = false;
        }

        if let Phase::Right {
            left,
            kind,
            count,
            inverted,
        } = self.phase
        {
            self.right[count] = sym;
            let count = count + 1;
            if count == 54 {
                self.phase = Phase::Search;
                let left_copy = left;
                let mut symbols = [0.0f32; 132];
                symbols[..54].copy_from_slice(&left_copy);
                symbols[54..78].copy_from_slice(&self.sync_snapshot);
                symbols[78..].copy_from_slice(&self.right);
                self.decode(&symbols, kind, inverted, events);
            } else {
                self.phase = Phase::Right {
                    left,
                    kind,
                    count,
                    inverted,
                };
            }
            return;
        }

        self.hist.push_back(sym);
        if self.hist.len() > 78 {
            self.hist.pop_front();
        }
        if self.hist.len() < 78 {
            return;
        }
        let mut window = [0.0f32; 24];
        let start = self.hist.len() - 24;
        for (i, slot) in window.iter_mut().enumerate() {
            *slot = self.hist[start + i];
        }
        if let Some((kind, score)) = best_sync(&window) {
            if score > 0.80 {
                let mut left = [0.0f32; 54];
                for (i, slot) in left.iter_mut().enumerate() {
                    *slot = self.hist[i];
                }
                self.sync_snapshot = window;
                self.phase = Phase::Right {
                    left,
                    kind,
                    count: 0,
                    inverted: kind == SyncKind::Data,
                };
                self.since_sync = 0;
                self.status.synced = true;
                self.status.inverted = kind == SyncKind::Data;
                self.status.slot = 0;
                events.push(RxEvent::Sync(SyncInfo {
                    mode: DvMode::Dmr,
                    slot: 0,
                    confidence: score,
                    inverted: false,
                    position: self.front.symbols(),
                }));
            }
        }
    }

    fn decode(
        &mut self,
        symbols: &[f32; 132],
        _kind: SyncKind,
        inverted: bool,
        events: &mut Vec<RxEvent>,
    ) {
        // The burst is complete: drop the sync/payload history so the
        // detector cannot re-fire on the same window as it slides out.
        self.hist.clear();
        let amp = mean_abs(&symbols[..]).max(1e-6) * 1.5;

        // The voice sync is unambiguous: a voice burst must never be fed to
        // the data decoder, because a chance BPTC/RS pass would hide the
        // AMBE frames. This matters for real voice payloads.
        if _kind == SyncKind::Voice {
            let pos = self.front.symbols();
            let gap = pos.saturating_sub(self.last_voice_pos);
            self.last_voice_pos = pos;
            if gap > VOICE_CONTINUITY_SYMBOLS {
                return;
            }
            let (voice_bits, evm) = slice(symbols, amp, inverted);
            let vf = burst::decode_voice(&pack(&voice_bits));
            for frame in vf {
                self.status.frames_ok += 1;
                self.seq = self.seq.wrapping_add(1);
                let mut data = [0u8; 24];
                data[..9].copy_from_slice(&frame);
                events.push(RxEvent::Voice(VoiceFrame {
                    mode: DvMode::Dmr,
                    slot: 0,
                    codec: Codec::Ambe72,
                    seq: self.seq,
                    bits: 72,
                    data,
                    confidence: evm_to_snr(evm),
                }));
            }
            self.status.level_db = dv8_core::amp_to_db(amp);
            self.status.snr_db = evm_to_snr(evm);
            self.status.timing_lock = self.front.timing_lock();
            return;
        }

        // Data bursts carry their own CRC and RS parity, so try both
        // polarities and prefer a validated decode over a voice guess.
        let (bits, _evm) = slice(symbols, amp, false);
        let burst = pack(&bits);
        if let Some(data) = burst::decode_data(&burst) {
            self.emit_data(data, false, events);
            return;
        }
        let (inv_bits, _) = slice(symbols, amp, true);
        if let Some(data) = burst::decode_data(&pack(&inv_bits)) {
            self.emit_data(data, true, events);
            return;
        }
    }

    fn emit_data(&mut self, data: DataBurst, inverted: bool, events: &mut Vec<RxEvent>) {
        self.status.frames_ok += 1;
        self.status.inverted = inverted;
        if let Some(lc) = data.lc {
            match data.data_type {
                // FLCO 0x00/0x03 are group/unit voice headers. Other
                // opcodes (notably 0x04 short data) are not voice calls and
                // must not be reported as a voice header.
                1 if lc.flco == 0x00 || lc.flco == 0x03 => {
                    events.push(RxEvent::Header(header_info(lc, data.color_code)));
                }
                1 => {
                    let mut payload = [0u8; 32];
                    payload[..9].copy_from_slice(&lc.to_bytes());
                    events.push(RxEvent::Data {
                        mode: DvMode::Dmr,
                        slot: 0,
                        kind: lc.flco,
                        bits: 72,
                        data: payload,
                    });
                }
                2 => events.push(RxEvent::End {
                    mode: DvMode::Dmr,
                    slot: 0,
                }),
                _ => {}
            }
        } else if data.data_type == 9 {
            self.status.frames_ok += 1;
        }
    }
}

impl Receiver for DmrReceiver {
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
        self.hist.clear();
        self.phase = Phase::Search;
        self.since_sync = 0;
        self.seq = 0;
        self.last_voice_pos = 0;
        self.status = RxStatus {
            mode: DvMode::Dmr,
            level_db: -120.0,
            ..RxStatus::default()
        };
    }
}

fn mean_abs(x: &[f32]) -> f32 {
    x.iter().map(|v| v.abs()).sum::<f32>() / x.len().max(1) as f32
}

fn best_sync(window: &[f32; 24]) -> Option<(SyncKind, f32)> {
    let energy: f32 = window.iter().map(|v| v * v).sum::<f32>().sqrt();
    if energy < 1e-9 {
        return None;
    }
    let mut best = (SyncKind::Voice, -1.0f32);
    for pat in SYNC_PATTERNS {
        let expected = sync_symbols(pat.word);
        let dot: f32 = window.iter().zip(expected.iter()).map(|(a, b)| a * b).sum();
        let norm = (expected.iter().map(|v| v * v).sum::<f32>()).sqrt();
        let score = dot / (energy * norm + 1e-9);
        if score > best.1 {
            best = (pat.kind, score);
        }
    }
    Some(best)
}

fn slice(symbols: &[f32], amp: f32, invert: bool) -> (Vec<u8>, f32) {
    let mut bits = Vec::with_capacity(264);
    let mut err = 0.0f32;
    for &y0 in symbols {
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
        bits.push(dibit >> 1);
        bits.push(dibit & 1);
    }
    (bits, err / symbols.len().max(1) as f32)
}

fn pack(bits: &[u8]) -> [u8; 33] {
    let bytes = crate::bits_to_bytes(bits);
    let mut out = [0u8; 33];
    out.copy_from_slice(&bytes[..33]);
    out
}

fn evm_to_snr(mse: f32) -> f32 {
    let signal = 5.0 / 9.0;
    if mse <= 1e-9 {
        60.0
    } else {
        (10.0 * (signal / mse).log10()).clamp(-20.0, 60.0)
    }
}

fn header_info(lc: crate::Lc, cc: u8) -> HeaderInfo {
    HeaderInfo {
        mode: DvMode::Dmr,
        slot: 0,
        kind: HeaderKind::VoiceHeader,
        src: id_callsign(lc.src),
        dst: id_callsign(lc.dst),
        rpt1: Callsign::EMPTY,
        rpt2: Callsign::EMPTY,
        id: lc.dst,
        color_code: cc,
        call_type: lc.flco,
        text: dv8_core::Text::EMPTY,
    }
}
