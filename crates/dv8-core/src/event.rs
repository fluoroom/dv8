//! Mode-independent event vocabulary.
//!
//! RX events are intentionally small and `Copy` so a receiver can emit them
//! from an audio callback without allocating per frame. Metadata events are
//! larger but rare (a handful per second at most).

use std::fmt;

use crate::error::{DvError, Result};
use crate::MAX_VOICE_BITS;

/// Digital voice mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DvMode {
    /// M17: open specification, Codec2 3200 voice, 4FSK.
    #[default]
    M17,
    /// DMR Tier II: 2-slot TDMA, 4FSK, AMBE+2 voice.
    Dmr,
    /// D-STAR DV: GMSK, AMBE+2 72-bit voice frames.
    DStar,
    /// Yaesu System Fusion: C4FM, AMBE+2 72-bit voice frames.
    Ysf,
    /// P25 Phase 1 (reserved for a future mode crate).
    P25,
}

impl DvMode {
    /// Short uppercase name, suitable for UI badges and logs.
    pub const fn name(self) -> &'static str {
        match self {
            Self::M17 => "M17",
            Self::Dmr => "DMR",
            Self::DStar => "D-STAR",
            Self::Ysf => "YSF",
            Self::P25 => "P25",
        }
    }

    /// Parse a mode name (case-insensitive, accepts `d-star`, `dstar`, `dmr`).
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("m17") {
            Some(Self::M17)
        } else if s.eq_ignore_ascii_case("dmr") {
            Some(Self::Dmr)
        } else if s.eq_ignore_ascii_case("d-star")
            || s.eq_ignore_ascii_case("dstar")
            || s.eq_ignore_ascii_case("d_star")
        {
            Some(Self::DStar)
        } else if s.eq_ignore_ascii_case("ysf")
            || s.eq_ignore_ascii_case("c4fm")
            || s.eq_ignore_ascii_case("fusion")
        {
            Some(Self::Ysf)
        } else if s.eq_ignore_ascii_case("p25") {
            Some(Self::P25)
        } else {
            None
        }
    }
}

impl fmt::Display for DvMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Voice codec carried by a frame payload.
///
/// The engine never encodes or decodes these; it only labels the opaque bits
/// so a frontend can route them to the right vocoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Codec {
    /// Codec2 3200 bit/s, 8 bytes per 20 ms frame (M17).
    Codec2_3200,
    /// AMBE+2 as carried by DMR: 49 bits per 20 ms frame.
    Ambe49,
    /// AMBE+2 as carried by D-STAR: 72 bits (9 bytes) per 20 ms frame.
    Ambe72,
    /// IMBE as carried by P25 Phase 1: 144 bits (18 bytes) per 20 ms frame,
    /// FEC included.
    Imbe,
    /// Opaque payload, no vocoder interpretation.
    Raw,
}

impl Codec {
    /// Number of bits in one coded voice frame.
    pub const fn bits(self) -> u16 {
        match self {
            Self::Codec2_3200 => 64,
            Self::Ambe49 => 49,
            Self::Ambe72 => 72,
            Self::Imbe => 144,
            Self::Raw => 0,
        }
    }

    /// Number of whole bytes needed to store one coded frame.
    pub const fn bytes(self) -> usize {
        match self {
            Self::Codec2_3200 => 8,
            Self::Ambe49 => 7, // 49 bits padded to 56
            Self::Ambe72 => 9,
            Self::Imbe => 18,
            Self::Raw => 0,
        }
    }

    /// Human readable label.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Codec2_3200 => "Codec2 3200",
            Self::Ambe49 => "AMBE+2 (DMR 49-bit)",
            Self::Ambe72 => "AMBE+2 (D-STAR 72-bit)",
            Self::Imbe => "IMBE (P25 144-bit)",
            Self::Raw => "raw",
        }
    }
}

/// A callsign or other short textual identifier (up to 16 ASCII bytes).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Callsign {
    buf: [u8; 16],
    len: u8,
}

impl Callsign {
    /// Empty callsign.
    pub const EMPTY: Self = Self {
        buf: [0; 16],
        len: 0,
    };

    /// Build from an ASCII string, rejecting invalid characters.
    ///
    /// Allowed: ASCII alphanumerics plus `/`, `-`, `_`, space, `@` and `.`.
    /// Maximum 16 bytes. The string is stored verbatim (no case folding).
    pub fn new(s: &str) -> Result<Self> {
        let bytes = s.as_bytes();
        if bytes.len() > 16 {
            return Err(DvError::BufferTooSmall);
        }
        if !bytes.iter().all(|&b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b' ' | b'@' | b'.')
        }) {
            return Err(DvError::InvalidConfig(
                "callsign must be ASCII alphanumeric",
            ));
        }
        let mut buf = [0u8; 16];
        buf[..bytes.len()].copy_from_slice(bytes);
        Ok(Self {
            buf,
            len: bytes.len() as u8,
        })
    }

    /// Build from raw bytes, truncating at the first NUL and at 16 bytes.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut buf = [0u8; 16];
        let n = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let n = n.min(16);
        buf[..n].copy_from_slice(&bytes[..n]);
        Self { buf, len: n as u8 }
    }

    /// Raw bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len as usize]
    }

    /// Borrow as a string slice (always valid UTF-8: restricted to ASCII).
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl fmt::Display for Callsign {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for Callsign {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// Free text carried by a mode (talker alias, D-STAR text, GPS sentence, ...).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text {
    buf: [u8; 64],
    len: u8,
}

impl Text {
    /// Empty text.
    pub const EMPTY: Self = Self {
        buf: [0; 64],
        len: 0,
    };

    /// Build from UTF-8 bytes, truncating on a character boundary.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut buf = [0u8; 64];
        let mut n = 0;
        for chunk in bytes.utf8_chunks() {
            let valid = chunk.valid();
            if n + valid.len() > 64 {
                let room = 64 - n;
                let mut cut = room;
                while cut > 0 && !valid.is_char_boundary(cut) {
                    cut -= 1;
                }
                buf[n..n + cut].copy_from_slice(&valid.as_bytes()[..cut]);
                n += cut;
                break;
            }
            buf[n..n + valid.len()].copy_from_slice(valid.as_bytes());
            n += valid.len();
            if !chunk.invalid().is_empty() {
                break;
            }
        }
        Self { buf, len: n as u8 }
    }

    /// Build from a string, truncating at 64 bytes.
    pub fn new(s: &str) -> Self {
        Self::from_bytes(s.as_bytes())
    }

    /// Raw bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len as usize]
    }

    /// Borrow as a string slice, replacing invalid sequences lossily is not
    /// possible without allocating; return `""` for corrupt text.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.len as usize
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What kind of metadata a [`HeaderInfo`] describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderKind {
    /// Start of a voice transmission (DMR voice LC header / D-STAR DV header).
    VoiceHeader,
    /// End of a voice transmission.
    VoiceTerminator,
    /// Link control carried inside a voice stream (DMR embedded LC).
    EmbeddedLc,
    /// M17 link setup frame.
    LinkSetup,
    /// Short text message / talker alias.
    Text,
    /// GPS position report.
    Gps,
    /// Control signalling block (DMR CSBK and friends).
    Control,
    /// Any other metadata frame.
    Other(u8),
}

impl HeaderKind {
    /// Short label for logging.
    pub const fn name(self) -> &'static str {
        match self {
            Self::VoiceHeader => "voice header",
            Self::VoiceTerminator => "terminator",
            Self::EmbeddedLc => "embedded LC",
            Self::LinkSetup => "link setup",
            Self::Text => "text",
            Self::Gps => "GPS",
            Self::Control => "control",
            Self::Other(_) => "other",
        }
    }
}

/// Decoded transmission metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeaderInfo {
    /// Mode that produced this header.
    pub mode: DvMode,
    /// TDMA slot (1 or 2) for DMR, 0 when not applicable.
    pub slot: u8,
    /// Kind of metadata.
    pub kind: HeaderKind,
    /// Source / calling station.
    pub src: Callsign,
    /// Destination: talkgroup name, callsign or broadcast address.
    pub dst: Callsign,
    /// First repeater field (D-STAR RPT1, M17 destination repeater).
    pub rpt1: Callsign,
    /// Second repeater field (D-STAR RPT2).
    pub rpt2: Callsign,
    /// Numeric address: DMR source/talkgroup id, or 0.
    pub id: u32,
    /// DMR colour code, or 0.
    pub color_code: u8,
    /// Mode specific call type (DMR: 0 group, 1 private, ...).
    pub call_type: u8,
    /// Free text payload, if any.
    pub text: Text,
}

impl HeaderInfo {
    /// Empty header for a given mode.
    pub const fn empty(mode: DvMode) -> Self {
        Self {
            mode,
            slot: 0,
            kind: HeaderKind::Other(0),
            src: Callsign::EMPTY,
            dst: Callsign::EMPTY,
            rpt1: Callsign::EMPTY,
            rpt2: Callsign::EMPTY,
            id: 0,
            color_code: 0,
            call_type: 0,
            text: Text::EMPTY,
        }
    }
}

/// One coded voice frame emitted by a receiver.
///
/// `bits` is the number of valid bits in `data` (MSB-first within each byte).
/// For M17 one event carries the 16-byte stream payload (two Codec2 frames);
/// for DMR `data` holds one 49-bit AMBE frame padded to 7 bytes; for D-STAR it
/// holds one 72-bit AMBE frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceFrame {
    /// Mode that produced the frame.
    pub mode: DvMode,
    /// TDMA slot (1/2) for DMR, 0 otherwise.
    pub slot: u8,
    /// Codec of the payload bits.
    pub codec: Codec,
    /// Transmitter frame counter, mode specific, for gap detection.
    pub seq: u32,
    /// Valid bits in `data`.
    pub bits: u16,
    /// Payload, MSB-first.
    pub data: [u8; 24],
    /// Soft confidence 0..1 (1 = perfectly consistent with the constellation).
    pub confidence: f32,
}

impl VoiceFrame {
    /// Empty frame for a mode/codec.
    pub const fn empty(mode: DvMode, codec: Codec) -> Self {
        Self {
            mode,
            slot: 0,
            codec,
            seq: 0,
            bits: 0,
            data: [0; 24],
            confidence: 0.0,
        }
    }

    /// Valid payload bytes (rounded up to whole bytes).
    pub fn bytes(&self) -> &[u8] {
        let n = ((self.bits as usize) + 7) / 8;
        &self.data[..n.min(16)]
    }
}

/// A payload queued for transmission.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TxPayload {
    /// Metadata to announce before/among voice frames.
    Header(HeaderInfo),
    /// One coded voice frame (already encoded by the frontend's vocoder).
    Voice(VoiceFrame),
    /// Opaque data frame (raw bits, mode specific payload type).
    Data {
        /// Mode specific payload type / service.
        kind: u8,
        /// Valid bits.
        bits: u16,
        /// Payload, MSB-first.
        data: [u8; 32],
    },
    /// Ask the transmitter to finish the current over (terminator / EOT).
    End,
}

/// Acquisition / sync event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyncInfo {
    /// Mode.
    pub mode: DvMode,
    /// TDMA slot, 0 if not applicable.
    pub slot: u8,
    /// Normalised correlation confidence 0..1.
    pub confidence: f32,
    /// True when the receiver had to invert symbol polarity to lock.
    pub inverted: bool,
    /// Stream position when the sync was detected (implementation defined).
    pub position: u64,
}

/// Receiver events.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RxEvent {
    /// A frame sync word was acquired or re-acquired.
    Sync(SyncInfo),
    /// Decoded metadata.
    Header(HeaderInfo),
    /// Decoded voice payload.
    Voice(VoiceFrame),
    /// Decoded non-voice data payload.
    Data {
        /// Mode.
        mode: DvMode,
        /// TDMA slot.
        slot: u8,
        /// Mode specific type.
        kind: u8,
        /// Valid bits.
        bits: u16,
        /// Payload.
        data: [u8; 32],
    },
    /// The transmission ended (terminator / EOT / loss of sync).
    End {
        /// Mode.
        mode: DvMode,
        /// TDMA slot.
        slot: u8,
    },
    /// A frame failed FEC or CRC after being addressed to us.
    FrameError {
        /// Mode.
        mode: DvMode,
        /// TDMA slot.
        slot: u8,
        /// Number of corrected/uncorrected bit errors if known.
        errors: u16,
    },
}

impl RxEvent {
    /// Mode this event belongs to, when it carries one.
    pub const fn mode(&self) -> Option<DvMode> {
        match self {
            Self::Sync(s) => Some(s.mode),
            Self::Header(h) => Some(h.mode),
            Self::Voice(v) => Some(v.mode),
            Self::Data { mode, .. } | Self::End { mode, .. } | Self::FrameError { mode, .. } => {
                Some(*mode)
            }
        }
    }
}

/// Continuous receiver status, polled by the UI at its own rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RxStatus {
    /// Detected or configured mode.
    pub mode: DvMode,
    /// True while the timing/FEC chain believes it is receiving a burst.
    pub synced: bool,
    /// TDMA slot currently being decoded (0 = any/none).
    pub slot: u8,
    /// Input level in dBFS (mean absolute symbol amplitude relative to full scale).
    pub level_db: f32,
    /// Estimated SNR in dB, from constellation error.
    pub snr_db: f32,
    /// Symbol timing loop lock quality, 0..1.
    pub timing_lock: f32,
    /// Correctly decoded frames.
    pub frames_ok: u64,
    /// Frames that failed CRC/FEC.
    pub frames_bad: u64,
    /// Bit errors corrected by FEC.
    pub bit_errors: u64,
    /// Total payload bits checked, for BER.
    pub bits_total: u64,
    /// True when the receiver is running with inverted polarity.
    pub inverted: bool,
    /// Frequency offset estimate in Hz (D-STAR carrier offset is meaningful;
    /// for discriminator input this normally reports DC drift).
    pub offset_hz: f32,
}

impl Default for RxStatus {
    fn default() -> Self {
        Self {
            mode: DvMode::default(),
            synced: false,
            slot: 0,
            level_db: -120.0,
            snr_db: 0.0,
            timing_lock: 0.0,
            frames_ok: 0,
            frames_bad: 0,
            bit_errors: 0,
            bits_total: 0,
            inverted: false,
            offset_hz: 0.0,
        }
    }
}

impl RxStatus {
    /// Raw bit error rate over all bits checked, if any.
    pub fn ber(&self) -> f32 {
        if self.bits_total == 0 {
            0.0
        } else {
            self.bit_errors as f32 / self.bits_total as f32
        }
    }
}

/// Continuous transmitter status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TxStatus {
    /// True between `key(true)` and `key(false)`.
    pub keyed: bool,
    /// Payloads waiting to be framed.
    pub queued: usize,
    /// Number of times the audio consumer asked for samples faster than the
    /// transmitter could produce them (should stay 0 in a healthy frontend).
    pub underruns: u64,
    /// Audio samples generated since the last reset.
    pub samples_out: u64,
}

/// Construct a `VoiceFrame` from raw codec bytes, validating the size.
pub fn voice_frame(
    mode: DvMode,
    codec: Codec,
    seq: u32,
    data: &[u8],
    bits: u16,
) -> Result<VoiceFrame> {
    if bits as usize > MAX_VOICE_BITS {
        return Err(DvError::PayloadTooLarge);
    }
    if data.len() > 24 {
        return Err(DvError::BufferTooSmall);
    }
    if bits > 0 && data.len() < ((bits as usize) + 7) / 8 {
        return Err(DvError::BadPayloadSize);
    }
    let mut buf = [0u8; 24];
    buf[..data.len()].copy_from_slice(data);
    Ok(VoiceFrame {
        mode,
        slot: 0,
        codec,
        seq,
        bits,
        data: buf,
        confidence: 1.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_roundtrip() {
        for m in [
            DvMode::M17,
            DvMode::Dmr,
            DvMode::DStar,
            DvMode::Ysf,
            DvMode::P25,
        ] {
            assert_eq!(DvMode::parse(m.name()), Some(m));
        }
    }

    #[test]
    fn callsign_validation() {
        assert_eq!(Callsign::new("N0CALL-7").unwrap().as_str(), "N0CALL-7");
        assert!(Callsign::new("bad!").is_err());
        assert!(Callsign::new("12345678901234567").is_err());
    }

    #[test]
    fn callsign_from_bytes_stops_at_nul() {
        let c = Callsign::from_bytes(b"W1AW\0\0\0");
        assert_eq!(c.as_str(), "W1AW");
    }

    #[test]
    fn text_truncates_utf8_safely() {
        let t = Text::new("hello wörld");
        assert_eq!(t.as_str(), "hello wörld");
        let long = "ü".repeat(40);
        let t = Text::new(&long);
        assert_eq!(t.as_str().chars().count(), 32);
    }

    #[test]
    fn voice_frame_size_checks() {
        let d = [0u8; 16];
        assert!(voice_frame(DvMode::M17, Codec::Codec2_3200, 0, &d[..8], 64).is_ok());
        assert!(voice_frame(DvMode::M17, Codec::Codec2_3200, 0, &d[..4], 64).is_err());
        assert!(voice_frame(DvMode::M17, Codec::Codec2_3200, 0, &d, 129).is_err());
    }
}
