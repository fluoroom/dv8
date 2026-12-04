# Vendored xombe

- Upstream: <https://github.com/x0rro/xombe>
- Commit copied: `2f0a8e744645b51c1749a39c8a4ee581fef1f20a`
- What is vendored: `src/`, `include/`, `LICENSE`, `README.md`.
- License: MIT (see `vendor/xombe/LICENSE`).
- Local additions: `native/shim.c`, `wasm/shim.c`, `build.rs`, `build-wasm.sh`,
  `ambe.wasm` (the prebuilt module).
- Local patch in `vendor/xombe/fec/stats.c`: the stock DMR error rule treated
  3+3 corrected Golay errors as a bad frame and muted at a 9.6% running error
  rate. Real discriminator captures sit at ~6 corrected bits per 72-bit frame
  and were silenced even though the voice decodes. Only uncorrectable words are
  now bad frames, and high-error muting waits for 20%. The patch is covered by
  `correctable_errors_still_play` in `src/lib.rs`; re-apply it when updating
  xombe, then rebuild `ambe.wasm` with `build-wasm.sh`.

To update, replace the vendor tree and rebuild `ambe.wasm` with
`build-wasm.sh` (Docker + emsdk). Native builds pick up the sources through
`build.rs` automatically.
