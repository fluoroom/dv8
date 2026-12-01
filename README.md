# dv8 — a reusable digital voice engine

**dv8 is a standalone, frontend-agnostic digital voice engine for analog radios.**
It takes the demodulated audio from a radio's 9600 baud / discriminator port,
recovers M17, DMR, D-STAR, YSF or P25, and turns payloads back into a waveform for the
radio's modulator input. It is **not an SDR engine**: there is no IQ stream and
no carrier recovery. The radio does the FM; dv8 does the data.

The engine is deliberately independent of any page, CLI or application so that
other frontends can reuse it — including frontends written by other people,
with different vocoders and different hardware.

```
         radio discriminator out ──► 48 kHz f32 ──► dv8 Receiver ──► RxEvent
         radio modulator in      ◄── 48 kHz f32 ◄── dv8 Transmitter ◄── TxPayload
```

* Rust 2021, `#![forbid(unsafe_code)]`; no C in the mode crates. The
  `dv8-ambe` crate links the vendored xombe C codec by design.
* Streaming push/pull API: no callbacks, no hidden threads, no realtime
  assumption inside the engine.
* Hot paths are allocation-free; the caller owns the audio and event buffers.
* Vocoders are **outside** the mode crates. M17 uses Codec2; DMR/D-STAR/YSF use
  AMBE through `dv8-ambe` (xombe). A mode only sees opaque voice bits, so the
  codec can be replaced without touching framing.

## Status

| Mode | RX | TX | Voice codec | Notes |
|---|---|---|---|---|
| **M17** | full | full | Codec2 3200 (open) | LSF, stream, FEC, LICH, superframe, preamble/EoT |
| **DMR** | voice + call control | voice + VLC header + terminator | AMBE+2 via `dv8-ambe` | BPTC/RS/SLOT FEC, MS/BS sync; CACH/EMB/CSBK pending |
| **D-STAR** | header + voice + slow data | header + voice + slow data + EOT | AMBE 2400 via `dv8-ambe` | K=3 FEC, 24×28 interleave, PN, CRC-16/X-25 |
| **YSF / C4FM** | header + voice | header + voice | AMBE+2 via `dv8-ambe` | FICH, CSD callsigns, V/D Mode 1 voice, DG-ID |
| **P25** | Phase 1 voice | Phase 1 voice | IMBE 7200 via blip25 | C4FM, NAC, LDU1/2, RS/Hamming link control, TDU; HDU/trunking/Phase 2 pending |

All five implemented modes have a complete voice chain inside dv8. M17 uses the
open Codec2 3200 codec; DMR, D-STAR and YSF use the MIT-licensed **xombe**
AMBE implementation, vendored in `dv8-ambe`; P25 Phase 1 uses the MIT-licensed
**blip25-vocoder** IMBE implementation. The CLI can encode a WAV and decode
received voice to a WAV; the wasm engine exposes the prebuilt AMBE module with
`engine.ambe_wasm()` and a `P25Vocoder` class. The mode crates still only
exchange opaque voice bits.

## Crates

| Crate | Purpose |
|---|---|
| `dv8-core` | traits, events, DSP (RRC/Gaussian, polyphase filtering, timing recovery), CRC/LFSR/interleaving |
| `dv8-m17` | M17 2.1.1 link layer, FEC, LSF, receiver, transmitter |
| `dv8-dmr` | DMR Tier II bursts, BPTC(196,96), RS(12,9), full LC, receiver, transmitter |
| `dv8-dstar` | D-STAR DV header, K=3 FEC, PN, voice/slow frames, receiver, transmitter |
| `dv8-ysf` | YSF/C4FM frames, FICH, CSD, V/D Mode 1 voice, receiver, transmitter |
| `dv8-ambe` | xombe-based AMBE/AMBE+2 encoder/decoder (DMR/YSF 2450, D-STAR 2400) |
| `dv8-p25` | P25 Phase 1 C4FM link layer: sync/NID, LDU1/2, LC FEC, IMBE frames, TDU |
| `dv8-scan` | automatic RX mode detection across the five receivers |
| `dv8-wasm` | `wasm-bindgen` API, Codec2 + AMBE module + blip25 IMBE for browsers |
| `dv8-cli` | native `dv8`: selftest, WAV modulate/demodulate with voice, loopback |

No mode crate depends on another mode crate, and no mode crate depends on a
vocoder.

## Using the engine from Rust

```rust
use dv8_core::{Receiver, Transmitter};
use dv8_m17::{M17Config, M17Receiver, M17Transmitter};

let mut rx = M17Receiver::new();
let mut events = Vec::new();
// feed arbitrary sized blocks of 48 kHz discriminator audio
rx.process(&samples, &mut events);
for event in events.drain(..) {
    // Header(LinkSetup), Voice { 16-byte payload }, End, Sync, ...
}

let mut tx = M17Transmitter::new(M17Config::default());
tx.key(true);
tx.push(/* TxPayload::Voice with a 16-byte M17 payload */)?;
let mut audio = vec![0.0; 960];
tx.pull(&mut audio);          // exactly 20 ms of modulator audio
```

A frontend only has to implement the small traits in `dv8_core::traits`
(`AudioSource`, `AudioSink`, `Ptt`) or call the wasm API. The receivers implement
`Receiver`, the transmitters implement `Transmitter`; both expose a `status()`
snapshot for meters and logging.

### Frontend rules that keep the engine reusable

1. **The engine owns no hardware.** Audio and PTT are traits/JS calls supplied by
   the frontend. This is why the same code runs in Chrome, the CLI, and could run
   on embedded Linux.
2. **48 kHz mono `f32` is the only audio format.** Resampling and device
   negotiation belong to the frontend.
3. **Voice bits are opaque.** M17 stream payloads are 16 bytes (two Codec2
   frames); DMR/D-STAR voice is 72 bits (9 bytes). The mode layer never inspects
   the codec.
4. **No allocation in the audio path.** Push into caller-provided buffers; drain
   events into a caller-provided `Vec`.

## WebAssembly API

`dv8-wasm` is built for `wasm32-unknown-unknown` and exported with
`wasm-bindgen --target no-modules`, so it works as a classic script from a
`file://` page (no ES modules, no fetch, no SharedArrayBuffer).

```js
await wasm_bindgen({ module_or_path: wasmBytes });
const engine = new wasm_bindgen.Engine();
const codec2 = new wasm_bindgen.Codec2Vocoder();   // M17 voice

engine.set_mode('m17');                            // 'm17' | 'dmr' | 'dstar' | 'ysf' | 'p25' | 'auto'
engine.configure_m17('N0CALL', '@ALL', 5, 'hello');
// engine.configure_ysf('N0CALL', 'ALL', 0);       // YSF source/dest/DG-ID
// engine.configure_p25(0x293, 0x123456, 0x789A, true); // NAC, src, dst, group
// set_mode('auto') feeds all five receivers; status().detected names the one
// that locked, and PTT uses it.
engine.set_tx_gain(0.5);

// AMBE frontends get the prebuilt standalone module from the engine:
const ambeBytes = engine.ambe_wasm();              // instantiate with WebAssembly

engine.key(true);
engine.push_codec2(codec2.encode(int16Pcm160));     // 8 bytes, 20 ms at 8 kHz
// or: engine.push_ambe(ambeFrame9);                // 9 bytes, 20 ms at 8 kHz
const p25 = new wasm_bindgen.P25Vocoder();         // P25 IMBE, 18 bytes/frame
engine.push_imbe(p25.encode(int16Pcm160));
const audio = new Float32Array(960);
engine.pull_tx(audio);                             // 48 kHz modulator audio

engine.process_rx(captureFloat32);
const events = JSON.parse(engine.poll());
const status = JSON.parse(engine.status());
```

Event JSON shapes (one array per `poll`):

```json
{"t":"sync","m":"M17","conf":0.98,"inv":false,"slot":0}
{"t":"hdr","m":"DMR","kind":"voice header","src":"4660","dst":"86","rpt1":"","rpt2":"","id":86,"cc":1,"callType":0,"text":""}
{"t":"voice","m":"M17","codec":"codec2","seq":42,"bits":128,"hex":"..."}
{"t":"data","m":"M17","slot":0,"kind":1,"bits":200,"hex":"..."}
{"t":"end","m":"D-STAR","slot":0}
```

`status()` returns mode, sync state, slot, input level, SNR estimate, lock
quality, frame counters, BER, polarity, TX keyed/queued/idle and the audio clock.
No JSON is produced inside the audio path; only `poll()`/`status()` allocate.

## Signal processing

```
RX: DC block → matched filter (RC, RRC or Gaussian) → decimate to 2 sps
    → eye-peak timing recovery (cubic interpolation) → soft symbols
    → mode sync detector → FEC → frames

TX: frames → symbols → polyphase pulse shaping at 48 kHz → gain → radio
```

* 4FSK modes: 4800 sym/s, 10 samples/symbol at 48 kHz. DMR uses RRC α=0.2,
  M17 RRC α=0.5, P25 raised-cosine α=0.2. DMR deviations are ±1.944/±0.648 kHz;
  M17 ±2.4/±0.8 kHz; P25 uses the 3:1 C4FM levels.
* D-STAR: 4800 sym/s binary GMSK, Gaussian BT=0.5, 10 samples/symbol.
* YSF: 4800 sym/s C4FM (4-level FSK), RRC α=0.2, 3:1 outer/inner deviation
  (typically ±1.8/±0.6 kHz), 100 ms frames of 960 bits.
* P25: 4800 sym/s C4FM, raised-cosine α=0.2, 3:1 levels, 180 ms LDUs of nine
  18-byte IMBE frames.
* The receive front end is amplitude-agnostic: sync correlation is normalised and
  the slicer tracks the outer deviation, so radio level and DC offset do not
  need calibration for decoding.
* Transmit level is a single gain (outer symbol → full scale). Calibrate it once
  per radio.

## Tests and verification

```bash
cargo test --workspace          # 100+ tests, no hardware required
cargo run -p dv8-cli -- selftest
cargo run -p dv8-cli -- mod   --mode m17 --out burst.wav
cargo run -p dv8-cli -- demod --mode m17 --in  burst.wav
```

The suite includes:

* DSP loopback with fractional timing offset, DC, gain and AWGN at 14/25 dB;
* M17 golden LSF/stream frames, on-air Type-4 vectors, Golay/CRC/callsign
  vectors, superframe and end-to-end TX→RX voice;
* DMR golden ETSI idle burst, MMDVM terminator burst, a constructed Voice LC
  header burst, BPTC/RS/SLOT vectors and TX→RX call control + voice;
* D-STAR golden 41-byte header, the exact 83-byte `EA A6` protected burst,
  scrambler/interleaver/CRC vectors and TX→RX header + voice;
* YSF golden FICH vectors and CSD callsign blocks generated with MMDVMHost,
  plus TX→RX header + voice;
* P25 golden LDU1/LDU2 frames (NID BCH, RS(24,12)/(24,16), Hamming(10,6),
  link control and status-symbol layout) generated with MMDVMHost, plus a
  TX→RX header + 9-frame voice loopback;
* automatic RX detection locks each of the five synthesized mode signals in
  `dv8-scan`; the CLI detects all five from WAVs and the page detects DMR in
  its self-test.

The browser build is self-tested end to end in Chrome from `file://`; see
`../difem` for the page and its build script.

## Automatic RX mode detection

`dv8-scan::ModeScanner` feeds the same discriminator audio to all five mode
receivers. Validated headers dominate the score, with sync/data/voice as weak
secondary evidence; the scanner locks when one mode leads clearly and keeps
feeding every receiver so it can switch when the signal does. Forwarded events
belong only to the selected mode.

From the engine:

```js
engine.set_mode('auto');
const st = JSON.parse(engine.status());
if (st.detected) {
  // PTT now uses st.detected; st.mode is the detected mode or "AUTO"
}
```

The CLI can scan a WAV:

```bash
dv8 demod --mode auto --in capture.wav --voice-out voice.wav
```

The page has an **AUTO** tab: RX detection is continuous, and PTT uses the
last-detected mode. Configure each mode in its own tab first; AUTO applies all
saved configurations at once. This is heuristic detection, not a parallel
multi-mode decoder: a false header can still win a weak-signal contest.

## Building wasm

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130    # must match Cargo.lock
cargo build -p dv8-wasm --target wasm32-unknown-unknown --release
wasm-bindgen --target no-modules --out-dir pkg --out-name dv8 \
  target/wasm32-unknown-unknown/release/dv8_wasm.wasm
```

Native builds need a C compiler: `dv8-ambe` compiles the vendored xombe sources
through `cc`. The wasm build does not need one — `crates/dv8-ambe/ambe.wasm` is
prebuilt and committed; rebuild it from the vendored sources with
`crates/dv8-ambe/build-wasm.sh` (Docker + emsdk).

`wasm-opt -O3` from Binaryen is optional but recommended (≈734 KB after
optimisation, including the embedded AMBE module and the blip25 IMBE codec).

## Legal

* dv8 itself is **MIT OR Apache-2.0**.
* **Codec2** is LGPL-2.1. The `codec2` crate used by the wasm and CLI frontends is
  an independent pure-Rust implementation; it is linked into those frontends,
  not into the mode crates.
* **AMBE/AMBE+2** are patented by DVSI. `dv8-ambe` vendors **xombe** (MIT), an
  independent reverse-engineered implementation; it is not DVSI-licensed. The
  vendor license and provenance are in `crates/dv8-ambe/vendor/xombe/LICENSE` and
  `THIRD_PARTY.md`. The mode crates remain codec-agnostic, so a licensed codec
  or dongle can replace it.
* **blip25-vocoder** is MIT and provides the P25 Phase 1 IMBE codec; see its
  patent notice. It is used by `dv8-cli` and `dv8-wasm`, not by the mode crates.
* The protocol facts (sync words, polynomials, interleaving, field layouts) come
  from the public specifications and were independently implemented. No GPL
  reference code was copied; see `PROJECT_STATE.md` for the verification notes.

## References

* M17 specification 2.1.1 — <https://github.com/M17-Project/M17_spec>
* ETSI TS 102 361-1/2 (DMR air interface and call control)
* D-STAR DV air interface as implemented by MMDVM / DStarRepeater / dsd-fme
* Codec2 — <https://github.com/drowe67/codec2>
* DSD-FME and OP25 for field-proven DMR/D-STAR behaviour
* xombe — <https://github.com/x0rro/xombe> (MIT AMBE/AMBE+2 codec and FEC)
* blip25-vocoder — <https://github.com/openBLIP25/blip25-vocoder> (MIT P25
  IMBE/AMBE+2 codec and wire formats)
* TIA-102.BABA / BABA-A (P25 Phase 1 voice and link control)
* Yaesu System Fusion (C4FM) framing as implemented by MMDVM/MMDVMHost
