# Third-party components

## xombe — AMBE / AMBE+2 codec

- Upstream: <https://github.com/x0rro/xombe>
- Vendored at: `crates/dv8-ambe/vendor/xombe` (C99 sources and headers)
- License: MIT (see `crates/crates/dv8-ambe/vendor/xombe/LICENSE`)
- Used by: `dv8-ambe` (native `cc` build), `dv8-cli`, and the prebuilt
  `crates/dv8-ambe/ambe.wasm` embedded in `dv8-wasm`.
- `build-wasm.sh` rebuilds the AMBE module from the vendored sources with
  Emscripten.
- AMBE and AMBE+2 are patented by Digital Voice Systems, Inc. xombe is an
  independent reverse-engineered implementation, not a DVSI-licensed codec.

## blip25-vocoder — P25 IMBE

- Upstream: <https://github.com/openBLIP25/blip25-vocoder>
- License: MIT; see its `PATENT_NOTICE.md` and `ATTRIBUTION.md`.
- Used by `dv8-cli` and `dv8-wasm` for P25 Phase 1 full-rate IMBE
  (18-byte wire frames with FEC, 160 samples per 20 ms).
- Not used by `dv8-p25`; the mode crate treats IMBE as opaque 144-bit frames.

## Codec2 — M17 voice

- Upstream C library: <https://github.com/drowe67/codec2> (LGPL-2.1)
- Rust `codec2` crate (pure Rust, LGPL-2.1/MIT), used by `dv8-wasm` and
  `dv8-cli`. Not used by the mode crates.

## Rust dependencies

- `cc` (MIT OR Apache-2.0) — builds the vendored xombe C sources for native
  targets.
- `wasm-bindgen` (MIT OR Apache-2.0) — wasm bindings.
- `hound` (Apache-2.0) — WAV I/O in `dv8-cli`.

The mode crates (`dv8-core`, `dv8-m17`, `dv8-dmr`, `dv8-dstar`, `dv8-ysf`) have
no third-party runtime dependencies.

## Protocol references

M17 specification and libm17 (GPL-2.0-or-later), ETSI TS 102 361, MMDVM /
MMDVMHost / DStarRepeater / dsd-fme / OP25 (GPL), and xombe were used as
protocol references. No GPL code was copied into the MIT/Apache-2.0 engine; see
`PROJECT_STATE.md`.
