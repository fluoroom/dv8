//! D-STAR receiver: GMSK discriminator audio in, headers and voice out.

use dv8_core::dsp::{gaussian, RxFrontEnd};
use dv8_core::event::{
    Codec, DvMode, HeaderInfo, HeaderKind, RxEvent, RxStatus, SyncInfo, VoiceFrame,
};
use dv8_core::{Callsign, Receiver};

use crate::consts::*;
use crate::frame;
use crate::header::Header;
use crate::{SPS, SUPERFRAME};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Search,
    Header { count: usize, bits: Vec<u8> },
    Frame { count: usize, bits: Vec<u8> },
}

/// D-STAR receiver.
pub struct DStarReceiver {
    front: RxFrontEnd,
    scratch: Vec<f32>,
    phase: Phase,
    shift: u32,
    invert: bool,
    eot_shift: u32,
    frame_idx: usize,
    seq: u32,
    status: RxStatus,
}

impl Default for DStarReceiver {
    fn default() -> Self {
        Self::new()
    }
}

impl DStarReceiver {
    /// Create a receiver.
    pub fn new() -> Self {
        let taps = gaussian::taps(0.5, SPS, 4);
        let mut front = RxFrontEnd::new(taps, SPS);
        front.set_timing_gains(0.12, 0.0005);
        Self {
            front,
            scratch: Vec::with_capacity(4096),
            phase: Phase::Search,
            shift: 0,
            invert: false,
            eot_shift: 0,
            frame_idx: 0,
            seq: 0,
            status: RxStatus {
                mode: DvMode::DStar,
                level_db: -120.0,
                ..RxStatus::default()
            },
        }
    }

    fn bit(&self, y: f32) -> u8 {
        let positive = y > 0.0;
        // Logical 1 is negative deviation; invert swaps the convention.
        ((!positive) ^ self.invert) as u8
    }

    fn on_bit(&mut self, bit: u8, events: &mut Vec<RxEvent>) {
        match &mut self.phase {
            Phase::Search => {
                self.shift = ((self.shift << 1) | bit as u32) & 0x00FF_FFFF;
                let normal = (self.shift ^ SYNC_HEADER).count_ones();
                let inverted = (self.shift ^ (!SYNC_HEADER & SYNC_HEADER_MASK)).count_ones();
                if normal <= 2 || inverted <= 2 {
                    self.phase = Phase::Header {
                        count: 0,
                        bits: Vec::with_capacity(660),
                    };
                    self.invert = inverted < normal;
                }
            }
            Phase::Header { count, bits } => {
                bits.push(bit);
                *count += 1;
                if *count == 660 {
                    let collected = std::mem::take(bits);
                    self.phase = Phase::Search;
                    self.decode_header(&collected, events);
                }
            }
            Phase::Frame { count, bits } => {
                bits.push(bit);
                *count += 1;
                self.eot_shift = (self.eot_shift << 1) | bit as u32;
                if self.eot_shift == SYNC_EOT {
                    self.seq = self.seq.wrapping_add(1);
                    events.push(RxEvent::End {
                        mode: DvMode::DStar,
                        slot: 0,
                    });
                    self.phase = Phase::Search;
                    return;
                }
                if *count == 96 {
                    let collected = std::mem::take(bits);
                    self.phase = Phase::Frame {
                        count: 0,
                        bits: Vec::with_capacity(96),
                    };
                    self.emit_frame(&collected, events);
                }
            }
        }
    }

    fn decode_header(&mut self, coded_bits: &[u8], events: &mut Vec<RxEvent>) {
        let mut block = [0u8; HEADER_BLOCK_BYTES];
        let mut buf = vec![0u8; HEADER_BLOCK_BYTES * 8];
        buf[4..4 + 660].copy_from_slice(&coded_bits[..660]);
        let packed = crate::bits_to_bytes(&buf);
        block.copy_from_slice(&packed);
        let header = Header::decode_block(&block).or_else(|| {
            // Retry with inverted bits.
            let flipped: Vec<u8> = coded_bits[..660].iter().map(|b| 1 - b).collect();
            let packed = crate::bits_to_bytes(&{
                let mut buf = vec![0u8; HEADER_BLOCK_BYTES * 8];
                buf[4..4 + 660].copy_from_slice(&flipped);
                buf
            });
            block.copy_from_slice(&packed);
            self.invert = !self.invert;
            Header::decode_block(&block)
        });
        if let Some(header) = header {
            self.status.frames_ok += 1;
            self.status.synced = true;
            self.frame_idx = 0;
            self.phase = Phase::Frame {
                count: 0,
                bits: Vec::with_capacity(96),
            };
            events.push(RxEvent::Sync(SyncInfo {
                mode: DvMode::DStar,
                slot: 0,
                confidence: 1.0,
                inverted: self.invert,
                position: self.front.symbols(),
            }));
            events.push(RxEvent::Header(HeaderInfo {
                mode: DvMode::DStar,
                slot: 0,
                kind: HeaderKind::VoiceHeader,
                src: header.source_call(),
                dst: header.urcall_call(),
                rpt1: header.rptr1_call(),
                rpt2: header.rptr2_call(),
                id: 0,
                color_code: 0,
                call_type: 0,
                text: dv8_core::Text::EMPTY,
            }));
        } else {
            self.status.frames_bad += 1;
        }
    }

    fn emit_frame(&mut self, bits: &[u8], events: &mut Vec<RxEvent>) {
        let bytes = crate::bits_to_bytes(bits);
        let frame: [u8; 12] = bytes[..12].try_into().unwrap();
        let (voice, slow) = frame::split_frame(&frame);
        if self.frame_idx % SUPERFRAME == 0 && !frame::is_data_sync(&slow) {
            // Lost frame alignment: go back to searching for a header.
            self.phase = Phase::Search;
            return;
        }
        self.seq = self.seq.wrapping_add(1);
        let mut data = [0u8; 24];
        data[..9].copy_from_slice(&voice);
        events.push(RxEvent::Voice(VoiceFrame {
            mode: DvMode::DStar,
            slot: 0,
            codec: Codec::Ambe72,
            seq: self.seq,
            bits: 72,
            data,
            confidence: 1.0,
        }));
        self.frame_idx += 1;
        self.status.frames_ok += 1;
    }
}

impl Receiver for DStarReceiver {
    fn process(&mut self, input: &[f32], events: &mut Vec<RxEvent>) {
        self.scratch.clear();
        self.front.process(input, &mut self.scratch);
        let symbols = std::mem::take(&mut self.scratch);
        for &y in &symbols {
            let bit = self.bit(y);
            self.on_bit(bit, events);
        }
        self.scratch = symbols;
        self.status.timing_lock = self.front.timing_lock();
        self.status.inverted = self.invert;
    }

    fn status(&self) -> RxStatus {
        let mut st = self.status;
        st.timing_lock = self.front.timing_lock();
        st.inverted = self.invert;
        st
    }

    fn reset(&mut self) {
        self.front.reset();
        self.phase = Phase::Search;
        self.shift = 0;
        self.eot_shift = 0;
        self.invert = false;
        self.frame_idx = 0;
        self.seq = 0;
        self.status = RxStatus {
            mode: DvMode::DStar,
            level_db: -120.0,
            ..RxStatus::default()
        };
    }
}

impl DStarReceiver {
    /// Header callsigns of the last decoded transmission.
    pub fn inverted(&self) -> bool {
        self.invert
    }
}

/// Parse a callsign field, exposed for frontends that keep raw headers.
pub fn callsign(bytes: &[u8]) -> Callsign {
    let end = bytes
        .iter()
        .rposition(|&b| b != b' ' && b != 0)
        .map(|i| i + 1)
        .unwrap_or(0);
    Callsign::from_bytes(&bytes[..end])
}
