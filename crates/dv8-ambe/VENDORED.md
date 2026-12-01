# Vendored xombe

- Upstream: <https://github.com/x0rro/xombe>
- Commit copied: `2f0a8e744645b51c1749a39c8a4ee581fef1f20a`
- What is vendored: `src/`, `include/`, `LICENSE`, `README.md`.
- License: MIT (see `vendor/xombe/LICENSE`).
- Local additions: `native/shim.c`, `wasm/shim.c`, `build.rs`, `build-wasm.sh`,
  `ambe.wasm` (the prebuilt module).

To update, replace the vendor tree and rebuild `ambe.wasm` with
`build-wasm.sh` (Docker + emsdk). Native builds pick up the sources through
`build.rs` automatically.
