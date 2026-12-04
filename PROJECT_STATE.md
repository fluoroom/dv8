# dv8 — project state

Snapshot: **2026-12-04**, version **0.5.0**. Repository: <https://github.com/fluoroom/dv8>.

This document is the honest handover: what is implemented and verified, what is
approximate, and what a next contributor should do first.

## 1. Summary

dv8 is a working, tested, frontend-independent digital voice engine for the
9600 baud / discriminator audio port of analog radios. It implements M17, DMR
Tier II, D-STAR DV, YSF and P25 Phase 1 at the link/RF layer, with a shared
48 kHz DSP front end and a small web/CLI surface.

* **136 automated tests pass** (`cargo test --workspace`), no hardware needed.
* The **native CLI** round-trips all five modes end to end with real voice
  (`dv8 selftest`: audio RMS 1.0k–5.1k), and `mod`/`demod` can encode and decode
  AMBE and IMBE voice to WAV.
* The **browser build** self-tests all five modes from `file://` in Chrome
  (`dist/difem.html?selftest=1` → `data-selftest="pass"`), with decoded audio
  (RMS 2.4k–5.2k) from the AMBE and IMBE codecs exposed by the engine; the same
  self-test auto-detects a DMR signal with `dv8-scan`.
* **AUTO RX** runs all five receivers on the same discriminator audio, locks on
  sync/header evidence (DMR's 48-bit sync outweighs M17's 16-bit sync; M17
  voice is gated on a CRC-valid LSF) and follows the detected mode for TX.
* **First real DMR voice capture validated** (434.200 repeater, flat
  discriminator): DMR RX now plays marginal but correctable frames instead of
  muting them; a 62.5 s capture went from digital silence to voice audio. See
  the real-capture section below and the `dv8-ambe/VENDORED.md` patch.
* The wasm build needs no C toolchain (the AMBE module is prebuilt); native
  builds compile the vendored xombe C codec. No GPL code was copied into the
  engine.

## 2. What works

### Shared core

| Area | Status |
|---|---|
| DC blocking, RRC/Gaussian matched filters, integer polyphase decimation | done |
| Eye-peak symbol timing recovery at 2 sps with cubic interpolation | done, validated at 14/25 dB AWGN |
| Soft-symbol sync correlation, polarity handling | done per mode |
| CRC-16/CCITT, CRC-8, CRC-16/M17, CRC-16/X-25 | done |
| Hamming, Golay(24,12), Golay(20,8) | done |
| Convolutional K=5 and K=3 Viterbi with erasures | done |
| Streaming polyphase transmit shaper | done |
| `Receiver` / `Transmitter` / `AudioSource` / `AudioSink` / `Ptt` traits | done |
| Zero-allocation audio path | done (steady state) |

### M17 (spec 2.1.1)

Implemented and golden-vector verified:

* 4800 sym/s 4FSK, RRC α=0.5, ±2.4/±0.8 kHz deviation;
* 16-bit syncs (LSF, stream, packet, BERT), preamble and EoT;
* LSF 240 bits with CRC-16/M17 and base-40 callsigns;
* TYPE/META (text META decoded into the header event);
* convolutional K=5 rate 1/2, P1/P2/P3 puncturing, QPP interleaver,
  fixed 368-bit randomizer;
* Golay(24,12) LICH, LICH_CNT, 6-frame LSF superframe reconstruction;
* stream frames (FN + 128 payload bits), end-of-stream bit;
* transmitter: preamble → LSF → stream frames → EoT; 16-byte payloads
  (two Codec2 3200 frames) and 8-byte half-frames accepted;
* receiver emits LinkSetup headers, 16-byte voice payloads, data frames, End.

Golden checks: the exact LSF on-air frame, the exact stream on-air frame,
callsign/CRC/Golay vectors from the specification and libm17.

Not done: packet TX, BERT TX, optional encryption scramblers, V3 draft,
periodic LSF repetition (a stream starts with one LSF; late joiners can
reconstruct it from LICH chunks after six frames).

### DMR Tier II

Implemented:

* 4800 sym/s 4FSK, RRC α=0.2, ±1.944/±0.648 kHz deviation;
* 264-bit bursts (27.5 ms) in 30 ms slots and 60 ms frames;
* BS/MS voice and data sync patterns, polarity resolution;
* BPTC(196,96) encoder/decoder with iterative Hamming row/column correction;
* RS(12,9) over GF(2^8), masked full-LC parity, single-symbol correction;
* SLOT PDU Golay(20,8) (colour code + data type);
* Voice LC header and Terminator (group or unit-to-unit), with DST/SRC/CC/SO;
* voice bursts as three 72-bit AMBE codewords (opaque);
* transmitter: repeated Voice LC header → voice bursts (subscriber/MS sync,
  selected timeslot, silence for the other slot) → terminator;
* receiver: header/terminator, voice frames, raw silence frames;
* voice-sync bursts are decoded as voice directly (they are never fed to the
  data decoder, where a chance BPTC/RS pass could hide AMBE frames).

Golden checks: ETSI idle message 96→196 bits and the full 264-bit burst; the
MMDVM `TERMINATOR_DATA` burst decoded to CC=1/DT=2/empty LC; a constructed Voice
LC header burst (DST=1, SRC=2) encoded and decoded bit-exactly.

Not done (next priorities):

* CACH (TACT + Short LC) on receive and transmit;
* embedded LC fragments and the A–F superframe EMB structure (the transmitter
  currently sends the voice sync in every burst, which is fine for simplex and
  for DSD-FME but is not the full repeater superframe);
* CSBK / UDT / data bursts, talker alias / GPS / SMS;
* CACH-based slot discovery and BS-vs-MS inference.
* AMBE FEC is handled outside the mode crate by `dv8-ambe`.

### D-STAR DV

Implemented:

* 4800 sym/s binary GMSK, Gaussian BT=0.5, 10 samples/symbol;
* on-air bits LSB-first, logical 1 = negative deviation;
* 96-bit frames: 72 voice + 24 slow data;
* 41-byte header, CRC-16/X-25 little-endian, K=3 rate-1/2 convolutional code,
  24×28 block interleaver, 4-bit lead, 127-bit header PN;
* header sync `0x557650`, data sync `55 2D 16`, EOT `55 55 55 55 C8 7A` ×3;
* slow-data scrambler `70 4F 93`, frame-0 data sync, superframe counter;
* transmitter: 120-byte preamble → `EA A6` + protected header → 20 ms frames
  → EOT;
* receiver: header recovery with CRC, voice frames, EOT.

Golden checks: the exact 41-byte calibration header (CRC `0x6AA9`), the exact
83-byte protected header block, PN/slow-scramble/interleave vectors, and a
TX→RX header + voice loopback.

Not done: slow-data text/GPS/header-copy generation and parsing (currently
filler bytes), late-entry alignment via the data sync, fast data, DD mode.

### Yaesu System Fusion (YSF / C4FM)

Implemented and golden-vector verified:

* 4800 sym/s C4FM (4-level FSK), RRC α=0.2, 100 ms frames (960 bits), 40-bit
  sync `D4 71 C9 63 4D`, 200-bit FICH, 720-bit payload;
* FICH: four Golay(24,12) words, K=5 rate-1/2 convolutional code, the YSF
  100-pair interleaver, CCITT-16 (init 0, final complement) CRC;
* CSD callsign channel: 20 bytes of source/destination callsigns, whitening,
  CCITT CRC, K=5 code and the 180-pair interleaver into 45 bytes;
* V/D Mode 1 voice: five 72-bit AMBE+2 codewords per 100 ms frame, with the
  five 9-byte data chunks carrying CSD1 in every frame;
* header frame (FI=header, CSD1 in data chunks, CSD2 in voice chunks),
  communications frames and a terminator frame; 200 ms preamble of 0x77;
* DG-ID encoded/decoded in the FICH;
* receiver emits callsign header changes, voice frames and end events.

Golden checks: the exact FICH bytes for a header and a communications frame, and
the exact 45-byte CSD1/CSD2 blocks, were generated with MMDVMHost's own
`YSFFICH`/`YSFPayload` encoders and reproduced bit-for-bit in Rust. A TX→RX
header + voice loopback passes in the crate, the CLI and the browser.

Not done: V/D Mode 2, voice-FR/data-FR, text/GPS/D-PRS/WIRES-X, DG-ID receive
filtering, low-deviation mode, repeated headers for late entry (CSD1 is present
in every communications frame), and the YSF end-of-call semantics beyond the
terminator frame.

### AMBE voice (`dv8-ambe`)

* Vendored **xombe** (MIT, C99): encoder, decoder and DMR/D-STAR channel FEC.
* `Codec::Dmr` = AMBE+2 2450 + DMR rate-33 FEC (used by DMR and YSF);
  `Codec::DStar` = AMBE 2400 + D-STAR FEC.
* Native API: `Encoder` produces 9-byte frames from 160 samples at 8 kHz with a
  3/4-frame lookahead and a `flush`; `Decoder` returns 160 samples per frame.
* The wasm build uses a prebuilt standalone module (`ambe.wasm`, committed) and
  exposes it as `Engine::ambe_wasm()`; no Emscripten or C compiler is needed to
  build the Rust wasm.
* CLI: `mod` encodes a 500 Hz tone into real AMBE; `demod --voice-out FILE.wav`
  writes decoded 8 kHz audio; `selftest` and `loopback` require audio RMS > 50.
* Five crate tests cover both codec round-trips, the wasm asset and the
  correctable-error regression below.

### Real-capture DMR validation (2026-12-04)

The first real DMR voice capture (434.200 repeater, FTM-150R + Digirig 9600
flat discriminator, 48 kHz) exposed a codec policy bug rather than a modem bug:

* The stock xombe DMR rule counted 3+3 corrected Golay errors as a bad frame
  and muted after three in a row, and muted above a 9.6% running error rate.
  The capture sits at ~6 corrected bits per 72-bit frame, so `dv8 demod` emitted
  2298 frames of digital silence.
* `vendor/xombe/fec/stats.c` now treats only uncorrectable words as bad and
  mutes at 20%. The same capture decodes to voice (audio RMS 2039); the
  `dmrrec7.wav` capture gives RMS 3165. DSD-FME/mbelib cross-checks confirm the
  frames are valid and the call is on TS2.
* `correctable_errors_still_play` flips 3 C0 and 3 C1 air bits and requires the
  decoder to keep playing. `ambe.wasm` was rebuilt from the patched sources.
* The capture is marginal (~8% raw bit errors); it is a policy/tolerance test,
  not a clean-signal benchmark.

### P25 Phase 1 (C4FM / IMBE)

Implemented:

* 4800 sym/s C4FM, 2 bits/symbol, 9600 bps, raised-cosine α=0.2 pulse shaping
  (the P25 transmit filter); hardware deviation calibration is pending;
* 48-bit frame sync `55 75 F5 FF 77 FF`, 64-bit BCH(63,16) NID with NAC and
  DUID, 216-byte LDU;
* status-symbol interleaving at bits 70/71 and every 72 bits;
* LDU1/LDU2: six Hamming(10,6) link-control chunks, RS(24,12)/RS(24,16) over
  GF(64), and nine 18-byte IMBE wire frames per LDU;
* transmitter: 240-byte 0x77 preamble, LDU1/LDU2 cadence, 18-byte TDU
  terminator, NAC/source/destination/group LC;
* receiver: sync, NID validation, IMBE extraction, LC-only call metadata, TDU
  end event; after a valid LDU it locks to the fixed 864-symbol cadence instead
  of re-correlating each sync, which fixed dropped LDUs;
* blip25-vocoder supplies the IMBE codec in `dv8-wasm` (as `P25Vocoder`),
  `dv8-cli` and the page; the mode crate only handles 144-bit frames.

Golden checks: exact 216-byte LDU1 and LDU2 frames generated with MMDVMHost
(NID, RS/Hamming LC, status layout) and a TX→RX header + 9-voice-frame loopback
per LDU.

Not done: HDU, TSDU/PDU/CSBK, trunking, encryption, RS error correction of the
LC (clean frames only) and P25 Phase 2.

### Automatic RX mode detection (`dv8-scan`)

Implemented:

* a `ModeScanner` that feeds the same 48 kHz audio to M17, DMR, D-STAR, YSF and
  P25 receivers simultaneously;
* header-weighted scoring (validated headers 10, P25/DMR/YSF/D-STAR; M17 3),
  with sync/data/voice as secondary evidence. Sync strength is mode-aware:
  DMR's 48-bit sync scores 0.5, M17's 16-bit sync 0.05, the rest 0.2. M17 voice
  is not scored until a CRC-valid LSF header has been seen, because noise
  produces M17 syncs continuously;
* lock when one mode leads clearly, continuous re-evaluation and mode switch;
* only the selected mode's events are forwarded to the frontend;
* `ScanStatus` also exposes per-mode event and weighted totals, and
  `dv8 demod --mode auto --verbose` prints the scores;
* the engine's `set_mode('auto')` and `status()` JSON (`auto`, `detected`) let
  PTT follow the detected mode; the CLI has `demod --mode auto`; the page has an
  AUTO tab and applies all saved mode configurations.

Tests: `dv8-scan` synthesizes a transmission in each of the five modes and
asserts the scanner locks onto it; the CLI detects all five from WAVs; the page
self-test detects DMR. On the real 434.200 DMR capture the scanner used to lock
as M17 and now locks DMR. This is still heuristic: a noise-only tail can let
M17 syncs accumulate, there is no hangtime yet, and a real radio bench is still
required.

### WebAssembly and CLI

* `dv8-wasm` exposes `Engine` (mode switching including `auto`, per-mode
  configuration, key, push Codec2/AMBE/IMBE, `pull_tx`, `process_rx`, JSON
  `poll`/`status`), `Codec2Vocoder`, `P25Vocoder`, and `Engine::ambe_wasm()`
  returning the standalone xombe module bytes.
* `dv8-cli` exposes `selftest`, `mod` (WAV with encoded voice), `demod` (WAV,
  optional `--voice-out` 8 kHz voice, and `--mode auto` for scanner-driven
  decode) and `loopback` (RMS-checked) for all five modes.
* Both use the same crates as any future frontend.

## 3. Verification method

Reference material was extracted into implementation notes (not committed to the
engine repository) from the M17 specification/libm17/mobilinkd, ETSI TS 102 361,
MMDVM/DStarRepeater/MMDVMHost/dsd-fme, and the Codec2 source. Constants were
cross-checked against at least two independent sources where possible. No GPL
source code was copied; the golden vectors are facts generated from the
specifications and cross-checked against reference implementations.

Tests are split by layer:

* **unit** — tables, CRCs, FEC round-trips, golden frames;
* **integration** — modulated audio through the real receive chain with
  fractional timing offset, DC, gain and noise;
* **end-to-end** — transmitter → receiver for all five modes (Rust, CLI and
  browser).

The browser self-test runs the wasm build inside the actual offline HTML file in
headless Chrome, which is the strongest available check without radios.

## 4. Known limitations / caveats

1. **AMBE is a reverse-engineered codec.** `dv8-ambe` vendors xombe (MIT), not
   a DVSI-licensed implementation. It works and is tested, but codec quality
   and patent provenance are separate from the MIT/Apache engine. The mode
   crates remain codec-agnostic, so a licensed codec or dongle can replace it.
2. **DMR is simplex/MS oriented.** Voice sync is sent every burst instead of the
   A–F embedded-signalling superframe; repeaters may still decode the call, but
   this is not a full Tier II subscriber implementation yet. CACH is not sent.
3. **D-STAR slow data is filler.** Text, GPS, D-PRS and the slow-data header
   copy are not generated; receivers that rely on the header copy for late entry
   will only see the initial header.
4. **M17 LSF is sent once per over.** Late joiners need six stream frames to
   rebuild it from LICH; there is no periodic LSF repetition yet.
5. **Voice modes have no CRC.** M17 stream payloads and DMR/D-STAR/YSF AMBE
   and P25 IMBE frames are protected only by their FEC; a false sync can emit
   garbage voice frames.
   FEC/CRC validation exists for call control but not for voice content. The sync
   thresholds are deliberately conservative but not perfect.
6. **Timing lock metric is unreliable** (it reads near zero even when the modem
   is locked). It is a UI diagnostic only, not used by the decoders.
7. **No TX hardware validation yet.** The first real RX discriminator capture
   now decodes (434.200 repeater, DMR), but levels, deviation, PTT polarity and
   the FTM-150 data-port behaviour still need a bench test. The engine tolerates
   a wide receive level range by design; transmit gain must be calibrated per
   radio.
8. **Web Serial is Chrome/Edge desktop only**, and permission persistence on
   `file://` is not guaranteed. A localhost server is the safer deployment.
9. **Performance is designed-in but not benchmarked** against a formal target.
   The DSP is O(taps/sample), allocation-free and runs comfortably faster than
   real time in release; no SIMD optimisation has been done.
10. **AUTO detection is heuristic.** It can lock late and adds five parallel
    receivers' CPU cost. DMR syncs now outweigh M17 false syncs and M17 voice
    waits for an LSF header, but a noise-only tail can still flip the mode after
    the hangtime margin. There is no simultaneous multi-mode decode.
11. **P25 is Phase 1 conventional only.** No HDU, TSDU/PDU/CSBK, trunking,
    encryption, LC Reed-Solomon correction or Phase 2; the exact filter and
    deviation match still need a hardware check.

## 5. Next steps (in order)

1. **Bench validation** with a radio, sound card and optocoupler: measure
   deviation vs gain, verify PTT, capture discriminator audio with M17/DMR/D-STAR
   signals from real radios, and run the demodulators on those captures. The DMR
   RX path now has a real marginal capture; confirm it by ear and get a cleaner
   one if possible.
2. **DMR CACH + embedded LC + superframe**: full A–F voice superframe, Short LC,
   CC/slot checks; then CSBK/UDT and talker alias.
3. **D-STAR slow data**: text (0x40), GPS/D-PRS (0x30), header copy (0x50/0x51),
   data-sync-based frame alignment and late entry.
4. **M17 completeness**: packet TX/RX, BERT, optional scrambler, periodic LSF,
   soft-decision Viterbi metrics in the event stream.
5. **Sync robustness**: feedforward timing/sync search per burst, better
   false-positive rejection (multi-burst consistency, EMB/CACH checks).
6. **YSF completeness**: text/GPS/D-PRS and WIRES-X payloads, V/D Mode 2,
   voice-FR/data-FR, DG-ID receive filtering, low-deviation operation and
   header repetition for late entry.
7. **AMBE follow-up**: xombe is integrated natively in the CLI and exposed to
   wasm. A DVSI-licensed codec or dongle backend can replace it behind the same
   `dv8-ambe` API.
8. **P25 completeness**: HDU, TSDU/PDU/CSBK, RS correction, trunking,
   encryption signalling and Phase 2 (TDMA/AMBE+2).
9. **AUTO robustness**: add hangtime/squelch against noise-only tails and expose
   the per-mode scores/evidence in the UI; tune on more real captures.
10. **Performance**: SIMD-friendly inner loops, benchmark harness, optional
   `no_std` core for embedded frontends.

## 6. Repository layout

```
crates/
  dv8-core/   DSP, FEC primitives, events, traits
  dv8-m17/    M17 mode
  dv8-dmr/    DMR mode
  dv8-dstar/  D-STAR mode
  dv8-ysf/    Yaesu System Fusion (C4FM) mode
  dv8-ambe/   xombe AMBE/AMBE+2 codec + vendored C + ambe.wasm
  dv8-p25/    P25 Phase 1 C4FM/NID/LDU/LC mode
  dv8-scan/   automatic RX mode scanner
  dv8-wasm/   wasm-bindgen API + Codec2 + AMBE bytes + P25 IMBE
  dv8-cli/    native binary (voice-capable)
```

`cargo fmt --all` is clean and `cargo build --workspace` has no warnings at this
snapshot. `cargo clippy --workspace` reports only stylistic lints (range loops,
`div_ceil`, `Default` suggestions); there are no correctness warnings.

## 7. Licensing and provenance

* dv8: MIT OR Apache-2.0.
* Codec2 crate: LGPL-2.1 / MIT; used only by frontends (`dv8-wasm`, `dv8-cli`),
  never by the mode crates.
* YSF facts were cross-checked against MMDVM/MMDVMHost (GPL); only protocol
  constants and independently generated vectors were used, not copied code.
* AMBE/AMBE+2: patented by DVSI. `dv8-ambe` vendors xombe (MIT), an independent
  reverse-engineered implementation; its MIT license and provenance are in
  `crates/dv8-ambe/vendor/xombe/LICENSE` and `THIRD_PARTY.md`. It is not DVSI-licensed
  and is not covered by the dv8 MIT/Apache grant.
* blip25-vocoder (MIT) supplies P25 IMBE encode/decode to the frontends; see its
  patent notice. The mode crate has no vocoder dependency.
* Protocol constants are facts. Reference implementations were read for
  verification; no GPL code, tables or comments were copied. Each mode's tests
  contain independently generated golden vectors.
