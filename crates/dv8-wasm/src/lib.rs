//! # dv8-wasm
//!
//! WebAssembly bindings for the dv8 engine.
//!
//! The API is deliberately small and JSON-based at the event boundary so any
//! frontend (not just the bundled page) can drive it:
//!
//! * `Engine::process_rx(&[f32])` — push 48 kHz discriminator audio;
//! * `Engine::pull_tx(&mut [f32])` — pull 48 kHz modulator audio;
//! * `Engine::key(bool)` / `push_*` — control the transmitter;
//! * `Engine::poll()` — drain decoded events as a JSON array;
//! * `Engine::status()` — JSON status for meters.
//!
//! Audio stays in `Float32Array`s and no JSON is produced inside the audio
//! path; only the 20 Hz-ish event poll allocates.

use blip25_vocoder::vocoder::{Rate as P25Rate, Vocoder as P25Codec};
use dv8_core::event::{Codec, DvMode, HeaderInfo, RxEvent, TxPayload, VoiceFrame};
use dv8_core::{Callsign, Receiver, Transmitter, SAMPLE_RATE};
use dv8_dmr::{DmrConfig, DmrReceiver, DmrTransmitter};
use dv8_dstar::{DStarConfig, DStarReceiver, DStarTransmitter};
use dv8_m17::{M17Config, M17Receiver, M17Transmitter};
use dv8_p25::{P25Config, P25Receiver, P25Transmitter};
use dv8_scan::ModeScanner;
use dv8_ysf::{YsfConfig, YsfReceiver, YsfTransmitter};
use wasm_bindgen::prelude::*;

/// Maximum number of events buffered between polls.
const MAX_EVENTS: usize = 512;

/// Unified dv8 engine for JS frontends.
#[wasm_bindgen]
pub struct Engine {
    mode: DvMode,
    m17_rx: M17Receiver,
    m17_tx: M17Transmitter,
    dmr_rx: DmrReceiver,
    dmr_tx: DmrTransmitter,
    dstar_rx: DStarReceiver,
    dstar_tx: DStarTransmitter,
    ysf_rx: YsfReceiver,
    ysf_tx: YsfTransmitter,
    p25_rx: P25Receiver,
    p25_tx: P25Transmitter,
    scanner: ModeScanner,
    auto: bool,
    events: Vec<RxEvent>,
    sample_clock: u64,
    rx_enabled: bool,
    rx_inverted: bool,
}

#[wasm_bindgen]
impl Engine {
    /// Bytes of the prebuilt standalone xombe AMBE module (DMR/YSF AMBE+2 and
    /// D-STAR AMBE 2400). Frontends instantiate it next to this engine.
    pub fn ambe_wasm(&self) -> Vec<u8> {
        dv8_ambe::AMBE_WASM.to_vec()
    }

    /// Create an engine in M17 mode with default configuration.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Engine {
        Engine {
            mode: DvMode::M17,
            m17_rx: M17Receiver::new(),
            m17_tx: M17Transmitter::new(M17Config::default()),
            dmr_rx: DmrReceiver::new(),
            dmr_tx: DmrTransmitter::new(DmrConfig::default()),
            dstar_rx: DStarReceiver::new(),
            dstar_tx: DStarTransmitter::new(DStarConfig::default()),
            ysf_rx: YsfReceiver::new(),
            ysf_tx: YsfTransmitter::new(YsfConfig::default()),
            p25_rx: P25Receiver::new(),
            p25_tx: P25Transmitter::new(P25Config::default()),
            scanner: ModeScanner::new(),
            auto: false,
            events: Vec::with_capacity(MAX_EVENTS),
            sample_clock: 0,
            rx_enabled: true,
            rx_inverted: false,
        }
    }

    /// Native engine sample rate (48000).
    pub fn sample_rate(&self) -> u32 {
        SAMPLE_RATE
    }

    /// Engine version string.
    pub fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    /// Select the active mode: `m17`, `dmr` or `dstar`.
    pub fn set_mode(&mut self, mode: &str) -> Result<(), JsValue> {
        if mode.eq_ignore_ascii_case("auto") {
            self.auto = true;
            self.scanner.reset();
            self.events.clear();
            return Ok(());
        }
        let m = DvMode::parse(mode).ok_or_else(|| JsValue::from_str("unknown mode"))?;
        if self.auto {
            self.auto = false;
            self.scanner.reset();
        }
        if m != self.mode {
            self.mode = m;
            self.events.clear();
            self.reset_receivers();
        }
        Ok(())
    }

    /// Current mode name.
    pub fn mode(&self) -> String {
        self.mode.name().to_string()
    }

    /// Configure the M17 link setup.
    pub fn configure_m17(
        &mut self,
        src: &str,
        dst: &str,
        type_: u16,
        text: &str,
    ) -> Result<(), JsValue> {
        let src_c = Callsign::new(src).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let dst_c = Callsign::new(dst).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let mut cfg = M17Config {
            src: src_c,
            dst: dst_c,
            type_,
            meta: [0; 14],
        };
        if !text.is_empty() {
            cfg = cfg.with_text(text);
        }
        self.m17_tx.set_config(cfg);
        Ok(())
    }

    /// Configure the DMR colour code, slot, IDs and call type.
    pub fn configure_dmr(
        &mut self,
        color_code: u8,
        slot: u8,
        src_id: u32,
        dst_id: u32,
        private: bool,
    ) -> Result<(), JsValue> {
        if color_code > 15 {
            return Err(JsValue::from_str("colour code must be 0..15"));
        }
        if slot != 1 && slot != 2 {
            return Err(JsValue::from_str("slot must be 1 or 2"));
        }
        if src_id > 0x00FF_FFFF || dst_id > 0x00FF_FFFF {
            return Err(JsValue::from_str("DMR IDs are 24-bit"));
        }
        self.dmr_tx.set_config(DmrConfig {
            color_code,
            slot,
            src_id,
            dst_id,
            unit_to_unit: private,
        });
        Ok(())
    }

    /// Configure the D-STAR header fields.
    pub fn configure_dstar(
        &mut self,
        mycall: &str,
        urcall: &str,
        rpt1: &str,
        rpt2: &str,
        suffix: &str,
    ) -> Result<(), JsValue> {
        let header = dv8_dstar::Header::new(rpt2, rpt1, urcall, mycall, suffix);
        self.dstar_tx.set_config(DStarConfig { header });
        Ok(())
    }

    /// Configure the YSF source/destination callsigns and DG-ID.
    pub fn configure_ysf(&mut self, src: &str, dst: &str, dgid: u8) -> Result<(), JsValue> {
        if dgid > 127 {
            return Err(JsValue::from_str("DG-ID must be 0..127"));
        }
        let src_c = Callsign::new(src).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let dst_c = Callsign::new(dst).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.ysf_tx.set_config(YsfConfig {
            src: src_c,
            dst: dst_c,
            dgid,
        });
        Ok(())
    }

    /// Peak audio amplitude of an outer symbol, 0..1.
    pub fn set_tx_gain(&mut self, gain: f32) {
        self.m17_tx.set_gain(gain);
        self.dmr_tx.set_gain(gain);
        self.dstar_tx.set_gain(gain);
        self.ysf_tx.set_gain(gain);
        self.p25_tx.set_gain(gain);
    }

    /// Key or unkey the transmitter.
    pub fn key(&mut self, on: bool) {
        match self.mode {
            DvMode::M17 => self.m17_tx.key(on),
            DvMode::Dmr => self.dmr_tx.key(on),
            DvMode::DStar => self.dstar_tx.key(on),
            DvMode::Ysf => self.ysf_tx.key(on),
            DvMode::P25 => self.p25_tx.key(on),
        }
    }

    /// Fill `out` with modulator audio. Returns the number of samples written.
    pub fn pull_tx(&mut self, out: &mut [f32]) -> usize {
        let n = match self.mode {
            DvMode::M17 => self.m17_tx.pull(out),
            DvMode::Dmr => self.dmr_tx.pull(out),
            DvMode::DStar => self.dstar_tx.pull(out),
            DvMode::Ysf => self.ysf_tx.pull(out),
            DvMode::P25 => self.p25_tx.pull(out),
        };
        n
    }

    /// Push 48 kHz discriminator audio.
    ///
    /// With [`Self::set_rx_inverted`] enabled the samples are negated before
    /// the receivers, which is the manual test aid for a radio or sound card
    /// that inverts the discriminator.
    pub fn process_rx(&mut self, input: &[f32]) {
        self.sample_clock = self.sample_clock.wrapping_add(input.len() as u64);
        if !self.rx_enabled {
            return;
        }
        if self.rx_inverted {
            let inverted: Vec<f32> = input.iter().map(|&x| -x).collect();
            self.process_rx_samples(&inverted);
        } else {
            self.process_rx_samples(input);
        }
    }

    /// Invert the receiver input polarity.
    ///
    /// This is a manual test aid: some radios and sound cards present the
    /// discriminator upside down, and the mode sync detectors are polarity
    /// sensitive. Changing the setting resets the receiver state.
    pub fn set_rx_inverted(&mut self, inverted: bool) {
        if self.rx_inverted != inverted {
            self.rx_inverted = inverted;
            self.reset_receivers();
            self.events.clear();
        }
    }

    /// True when receiver samples are negated in software.
    pub fn rx_inverted(&self) -> bool {
        self.rx_inverted
    }

    /// Enable or disable the receiver (keeps the audio clock running).
    pub fn set_rx_enabled(&mut self, on: bool) {
        self.rx_enabled = on;
    }

    /// Queue one 8-byte Codec2 3200 frame (M17 voice).
    pub fn push_codec2(&mut self, frame: &[u8]) -> Result<(), JsValue> {
        if frame.len() != 8 {
            return Err(JsValue::from_str("Codec2 3200 frames are 8 bytes"));
        }
        if self.mode != DvMode::M17 {
            return Err(JsValue::from_str("Codec2 is the M17 voice codec"));
        }
        let mut v = VoiceFrame::empty(DvMode::M17, Codec::Codec2_3200);
        v.bits = 64;
        v.data[..8].copy_from_slice(frame);
        self.m17_tx
            .push(TxPayload::Voice(v))
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Configure the P25 Phase 1 NAC, source/destination IDs and call type.
    pub fn configure_p25(
        &mut self,
        nac: u16,
        src: u32,
        dst: u32,
        group: bool,
    ) -> Result<(), JsValue> {
        if nac > 0x0FFF {
            return Err(JsValue::from_str("NAC must be 0..4095"));
        }
        if src > 0x00FF_FFFF {
            return Err(JsValue::from_str("P25 source ID is 24 bits"));
        }
        if group && dst > 0xFFFF {
            return Err(JsValue::from_str("P25 talkgroup is 16 bits"));
        }
        if !group && dst > 0x00FF_FFFF {
            return Err(JsValue::from_str("P25 unit ID is 24 bits"));
        }
        self.p25_tx.set_config(P25Config {
            nac,
            src,
            dst,
            group,
        });
        Ok(())
    }

    /// Queue one 18-byte (144-bit) P25 IMBE wire frame.
    pub fn push_imbe(&mut self, frame: &[u8]) -> Result<(), JsValue> {
        if self.mode != DvMode::P25 {
            return Err(JsValue::from_str("push_imbe requires P25 mode"));
        }
        if frame.len() != 18 {
            return Err(JsValue::from_str("P25 IMBE frames are 18 bytes (144 bits)"));
        }
        let mut v = VoiceFrame::empty(DvMode::P25, Codec::Imbe);
        v.bits = 144;
        v.data[..18].copy_from_slice(frame);
        self.p25_tx
            .push(TxPayload::Voice(v))
            .map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Queue one 9-byte (72-bit) AMBE codeword (DMR or D-STAR voice).
    pub fn push_ambe(&mut self, frame: &[u8]) -> Result<(), JsValue> {
        if frame.len() != 9 {
            return Err(JsValue::from_str("AMBE codewords are 9 bytes (72 bits)"));
        }
        if self.mode == DvMode::M17 {
            return Err(JsValue::from_str("M17 uses Codec2, not AMBE"));
        }
        let mut v = VoiceFrame::empty(self.mode, Codec::Ambe72);
        v.bits = 72;
        v.data[..9].copy_from_slice(frame);
        let result = match self.mode {
            DvMode::Dmr => self.dmr_tx.push(TxPayload::Voice(v)),
            DvMode::DStar => self.dstar_tx.push(TxPayload::Voice(v)),
            DvMode::Ysf => self.ysf_tx.push(TxPayload::Voice(v)),
            _ => return Err(JsValue::from_str("mode does not carry AMBE")),
        };
        result.map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// End the current over (terminator / EOT).
    pub fn end_over(&mut self) {
        match self.mode {
            DvMode::M17 => {
                let _ = self.m17_tx.push(TxPayload::End);
            }
            DvMode::Dmr => {
                let _ = self.dmr_tx.push(TxPayload::End);
            }
            DvMode::DStar => {
                let _ = self.dstar_tx.push(TxPayload::End);
            }
            DvMode::Ysf => {
                let _ = self.ysf_tx.push(TxPayload::End);
            }
            DvMode::P25 => {
                let _ = self.p25_tx.push(TxPayload::End);
            }
        }
    }

    /// True when the active transmitter has nothing left to send.
    pub fn tx_idle(&self) -> bool {
        match self.mode {
            DvMode::M17 => self.m17_tx.is_idle(),
            DvMode::Dmr => self.dmr_tx.is_idle(),
            DvMode::DStar => self.dstar_tx.is_idle(),
            DvMode::Ysf => self.ysf_tx.is_idle(),
            DvMode::P25 => self.p25_tx.is_idle(),
        }
    }

    /// Drain decoded events as a JSON array.
    pub fn poll(&mut self) -> String {
        let mut out = String::with_capacity(64 + self.events.len() * 96);
        out.push('[');
        for (i, ev) in self.events.drain(..).enumerate() {
            if i > 0 {
                out.push(',');
            }
            push_event_json(&mut out, &ev);
        }
        out.push(']');
        out
    }

    /// Current receiver/transmitter status as JSON.
    pub fn status(&self) -> String {
        let detected = if self.auto {
            self.scanner.detected()
        } else {
            None
        };
        let status_mode = detected.unwrap_or(self.mode);
        let st = if self.auto {
            self.scanner.receiver_status(status_mode)
        } else {
            match self.mode {
                DvMode::M17 => self.m17_rx.status(),
                DvMode::Dmr => self.dmr_rx.status(),
                DvMode::DStar => self.dstar_rx.status(),
                DvMode::Ysf => self.ysf_rx.status(),
                DvMode::P25 => self.p25_rx.status(),
            }
        };
        let tx = match self.mode {
            DvMode::M17 => self.m17_tx.status(),
            DvMode::Dmr => self.dmr_tx.status(),
            DvMode::DStar => self.dstar_tx.status(),
            DvMode::Ysf => self.ysf_tx.status(),
            DvMode::P25 => self.p25_tx.status(),
        };
        let mode_name = if self.auto {
            detected.map(|m| m.name()).unwrap_or("AUTO")
        } else {
            self.mode.name()
        };
        let detected_name = detected.map(|m| m.name()).unwrap_or("");
        format!(
            "{{\"mode\":\"{}\",\"auto\":{},\"detected\":\"{}\",\"synced\":{},\"slot\":{},\"levelDb\":{:.1},\"snrDb\":{:.1},\"lock\":{:.2},\"framesOk\":{},\"framesBad\":{},\"ber\":{:.5},\"inverted\":{},\"rxInverted\":{},\"txKeyed\":{},\"txQueued\":{},\"txIdle\":{},\"clockMs\":{}}}",
            mode_name,
            self.auto,
            detected_name,
            st.synced,
            st.slot,
            st.level_db,
            st.snr_db,
            st.timing_lock,
            st.frames_ok,
            st.frames_bad,
            st.ber(),
            st.inverted,
            self.rx_inverted,
            tx.keyed,
            tx.queued,
            self.tx_idle(),
            self.sample_clock as f64 * 1000.0 / SAMPLE_RATE as f64
        )
    }

    /// Reset receivers and transmitters.
    pub fn reset(&mut self) {
        self.reset_receivers();
        self.m17_tx.reset();
        self.dmr_tx.reset();
        self.dstar_tx.reset();
        self.ysf_tx.reset();
        self.p25_tx.reset();
        self.events.clear();
    }
}

impl Engine {
    fn process_rx_samples(&mut self, input: &[f32]) {
        if self.auto {
            let evs = self.scanner.process(input);
            self.events.extend(evs);
            if let Some(m) = self.scanner.detected() {
                self.mode = m;
            }
            if self.events.len() > MAX_EVENTS {
                let excess = self.events.len() - MAX_EVENTS;
                self.events.drain(..excess);
            }
            return;
        }
        let events = &mut self.events;
        match self.mode {
            DvMode::M17 => self.m17_rx.process(input, events),
            DvMode::Dmr => self.dmr_rx.process(input, events),
            DvMode::DStar => self.dstar_rx.process(input, events),
            DvMode::Ysf => self.ysf_rx.process(input, events),
            DvMode::P25 => self.p25_rx.process(input, events),
        }
        if self.events.len() > MAX_EVENTS {
            let excess = self.events.len() - MAX_EVENTS;
            self.events.drain(..excess);
        }
    }

    fn reset_receivers(&mut self) {
        self.m17_rx.reset();
        self.dmr_rx.reset();
        self.dstar_rx.reset();
        self.ysf_rx.reset();
        self.p25_rx.reset();
        self.scanner.reset();
    }
}

fn push_callsign(out: &mut String, c: Callsign) {
    out.push('"');
    for &b in c.as_bytes() {
        match b {
            b'"' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x20..=0x7E => out.push(b as char),
            _ => out.push('?'),
        }
    }
    out.push('"');
}

fn push_text(out: &mut String, t: dv8_core::Text) {
    out.push('"');
    for &b in t.as_bytes() {
        match b {
            b'"' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            b'\n' => out.push_str("\\n"),
            b'\r' => {}
            0x20..=0x7E => out.push(b as char),
            _ => out.push('?'),
        }
    }
    out.push('"');
}

fn push_hex(out: &mut String, data: &[u8], bits: u16) {
    let n = ((bits as usize) + 7) / 8;
    for (i, b) in data.iter().take(n.min(data.len())).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{b:02X}"));
    }
}

fn push_header(out: &mut String, h: &HeaderInfo) {
    out.push_str("{\"t\":\"hdr\",\"m\":\"");
    out.push_str(h.mode.name());
    out.push_str("\",\"kind\":\"");
    out.push_str(h.kind.name());
    out.push_str("\",\"src\":");
    push_callsign(out, h.src);
    out.push_str(",\"dst\":");
    push_callsign(out, h.dst);
    out.push_str(",\"rpt1\":");
    push_callsign(out, h.rpt1);
    out.push_str(",\"rpt2\":");
    push_callsign(out, h.rpt2);
    out.push_str(&format!(
        ",\"id\":{},\"cc\":{},\"callType\":{},\"text\":",
        h.id, h.color_code, h.call_type
    ));
    push_text(out, h.text);
    out.push('}');
}

fn push_event_json(out: &mut String, ev: &RxEvent) {
    match ev {
        RxEvent::Sync(s) => {
            out.push_str("{\"t\":\"sync\",\"m\":\"");
            out.push_str(s.mode.name());
            out.push_str(&format!(
                "\",\"conf\":{:.3},\"inv\":{},\"slot\":{}}}",
                s.confidence, s.inverted, s.slot
            ));
        }
        RxEvent::Header(h) => push_header(out, h),
        RxEvent::Voice(v) => {
            out.push_str("{\"t\":\"voice\",\"m\":\"");
            out.push_str(v.mode.name());
            out.push_str("\",\"codec\":\"");
            out.push_str(match v.codec {
                Codec::Codec2_3200 => "codec2",
                Codec::Ambe49 => "ambe49",
                Codec::Ambe72 => "ambe72",
                Codec::Imbe => "imbe",
                Codec::Raw => "raw",
            });
            out.push_str(&format!(
                "\",\"seq\":{},\"bits\":{},\"hex\":\"",
                v.seq, v.bits
            ));
            push_hex(out, &v.data, v.bits);
            out.push_str("\"}");
        }
        RxEvent::Data {
            mode,
            slot,
            kind,
            bits,
            data,
        } => {
            out.push_str("{\"t\":\"data\",\"m\":\"");
            out.push_str(mode.name());
            out.push_str(&format!(
                "\",\"slot\":{},\"kind\":{},\"bits\":{},\"hex\":\"",
                slot, kind, bits
            ));
            push_hex(out, data, *bits);
            out.push_str("\"}");
        }
        RxEvent::End { mode, slot } => {
            out.push_str("{\"t\":\"end\",\"m\":\"");
            out.push_str(mode.name());
            out.push_str(&format!("\",\"slot\":{slot}}}"));
        }
        RxEvent::FrameError { mode, slot, errors } => {
            out.push_str("{\"t\":\"err\",\"m\":\"");
            out.push_str(mode.name());
            out.push_str(&format!("\",\"slot\":{slot},\"errors\":{errors}}}"));
        }
    }
}

/// Codec2 3200 encoder/decoder (M17 voice).
#[wasm_bindgen]
pub struct Codec2Vocoder {
    enc: codec2::Codec2,
    dec: codec2::Codec2,
}

#[wasm_bindgen]
impl Codec2Vocoder {
    /// Create a 3200 bit/s Codec2 codec (160 samples = 8 bytes per frame).
    #[wasm_bindgen(constructor)]
    pub fn new() -> Codec2Vocoder {
        Codec2Vocoder {
            enc: codec2::Codec2::new(codec2::Codec2Mode::MODE_3200),
            dec: codec2::Codec2::new(codec2::Codec2Mode::MODE_3200),
        }
    }

    /// Samples per frame (160 at 8 kHz = 20 ms).
    pub fn frame_samples(&self) -> usize {
        self.enc.samples_per_frame()
    }

    /// Bytes per frame (8).
    pub fn frame_bytes(&self) -> usize {
        (self.enc.bits_per_frame() + 7) / 8
    }

    /// Encode exactly `frame_samples()` PCM samples into 8 bytes.
    pub fn encode(&mut self, pcm: &[i16]) -> Result<Vec<u8>, JsValue> {
        let n = self.enc.samples_per_frame();
        if pcm.len() < n {
            return Err(JsValue::from_str("not enough PCM samples"));
        }
        let mut bits = vec![0u8; self.frame_bytes()];
        self.enc.encode(&mut bits, &pcm[..n]);
        Ok(bits)
    }

    /// Decode 8 bytes into `frame_samples()` PCM samples.
    pub fn decode(&mut self, bits: &[u8]) -> Result<Vec<i16>, JsValue> {
        let n = self.dec.samples_per_frame();
        if bits.len() < self.frame_bytes() {
            return Err(JsValue::from_str("not enough codec bits"));
        }
        let mut pcm = vec![0i16; n];
        self.dec.decode(&mut pcm, bits);
        Ok(pcm)
    }
}

/// P25 Phase 1 IMBE vocoder (144-bit wire frames, 160 samples per 20 ms).
#[wasm_bindgen]
pub struct P25Vocoder {
    enc: P25Codec,
    dec: P25Codec,
}

#[wasm_bindgen]
impl P25Vocoder {
    /// Create a P25 Phase 1 full-rate codec.
    #[wasm_bindgen(constructor)]
    pub fn new() -> P25Vocoder {
        P25Vocoder {
            enc: P25Codec::new(P25Rate::FullRate7200x4400),
            dec: P25Codec::new(P25Rate::FullRate7200x4400),
        }
    }

    /// Encode 160 PCM samples (8 kHz) into an 18-byte IMBE wire frame.
    pub fn encode(&mut self, pcm: &[i16]) -> Result<Vec<u8>, JsValue> {
        if pcm.len() < 160 {
            return Err(JsValue::from_str("not enough PCM samples"));
        }
        self.enc
            .encode_pcm(&pcm[..160])
            .map_err(|e| JsValue::from_str(&format!("IMBE encode: {e}")))
    }

    /// Decode an 18-byte IMBE wire frame into 160 PCM samples.
    pub fn decode(&mut self, frame: &[u8]) -> Result<Vec<i16>, JsValue> {
        if frame.len() < 18 {
            return Err(JsValue::from_str("not enough IMBE bits"));
        }
        self.dec
            .decode_bits(&frame[..18])
            .map_err(|e| JsValue::from_str(&format!("IMBE decode: {e}")))
    }

    /// Flush the encoder's one-frame lookahead (returns the last frame).
    pub fn flush(&mut self) -> Vec<u8> {
        self.enc.flush_encode().pop().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escaping() {
        let mut s = String::new();
        push_callsign(&mut s, Callsign::new("N0CALL").unwrap());
        assert_eq!(s, "\"N0CALL\"");
    }

    #[test]
    fn codec2_roundtrip() {
        let mut c = Codec2Vocoder::new();
        assert_eq!(c.frame_samples(), 160);
        assert_eq!(c.frame_bytes(), 8);
        let pcm: Vec<i16> = (0..160)
            .map(|i| ((i as f32 * 0.2).sin() * 8000.0) as i16)
            .collect();
        let bits = c.encode(&pcm).unwrap();
        assert_eq!(bits.len(), 8);
        let out = c.decode(&bits).unwrap();
        assert_eq!(out.len(), 160);
    }
}

#[cfg(test)]
mod json_tests {
    use super::*;
    use dv8_core::event::{HeaderKind, SyncInfo, Text};

    #[test]
    fn dump_events() {
        let mut out = String::new();
        push_event_json(
            &mut out,
            &RxEvent::Sync(SyncInfo {
                mode: DvMode::M17,
                slot: 0,
                confidence: 0.9,
                inverted: false,
                position: 1,
            }),
        );
        println!("SYNC {out}");
        out.clear();
        let mut h = HeaderInfo::empty(DvMode::M17);
        h.kind = HeaderKind::LinkSetup;
        h.src = Callsign::new("N0CALL").unwrap();
        h.dst = Callsign::new("@ALL").unwrap();
        h.id = 5;
        h.call_type = 2;
        h.text = Text::new("hello");
        push_event_json(&mut out, &RxEvent::Header(h));
        println!("HDR {out}");
        out.clear();
        let mut v = VoiceFrame::empty(DvMode::M17, Codec::Codec2_3200);
        v.bits = 128;
        v.data = [0xAB; 24];
        push_event_json(&mut out, &RxEvent::Voice(v));
        println!("VOICE {out}");
        out.clear();
        push_event_json(
            &mut out,
            &RxEvent::End {
                mode: DvMode::Dmr,
                slot: 1,
            },
        );
        println!("END {out}");
    }

    #[test]
    fn manual_rx_inversion_recovers_dmr_voice() {
        const SILENCE: [u8; 9] = [0xB9, 0xE8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2A, 0x6B];

        // Generate a normal-polarity DMR voice signal.
        let mut tx = Engine::new();
        tx.set_mode("dmr").unwrap();
        tx.configure_dmr(1, 1, 0x1234, 0x56, false).unwrap();
        tx.key(true);
        let mut chunk = vec![0.0f32; 960];
        let mut audio = Vec::new();
        for _ in 0..300 {
            tx.push_ambe(&SILENCE).unwrap();
            let n = tx.pull_tx(&mut chunk);
            audio.extend_from_slice(&chunk[..n]);
        }
        assert!(
            audio.len() > 48_000,
            "TX produced only {} samples",
            audio.len()
        );

        // The discriminator is upside down; only the manual override can
        // recover it.
        for x in &mut audio {
            *x = -*x;
        }

        let decode = |inverted: bool| {
            let mut rx = Engine::new();
            rx.set_mode("dmr").unwrap();
            rx.set_rx_inverted(inverted);
            let mut voices = 0;
            for part in audio.chunks(480) {
                rx.process_rx(part);
                voices += rx.poll().matches("\"t\":\"voice\"").count();
            }
            voices
        };

        let normal = decode(false);
        let inverted = decode(true);
        assert!(
            normal < 10,
            "inverted audio decoded {normal} voice frames without the override"
        );
        assert!(
            inverted > 200,
            "manual inversion recovered only {inverted} voice frames"
        );
    }
}
