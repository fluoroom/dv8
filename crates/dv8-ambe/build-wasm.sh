#!/usr/bin/env bash
# Rebuild ambe.wasm from the vendored xombe sources with Emscripten.
# Requires Docker (emscripten/emsdk). The built module is committed so Rust
# wasm builds do not need a C toolchain.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"
SRC="common/bits.c common/params.c common/tone_table.c common/version.c common/voicing.c common/cquant.c \
dsp/fft.c dsp/window.c dsp/biquad.c dsp/lcg.c \
tables/tables.c tables/dsp_tables.c tables/cq_q15_tables.c tables/dstar_tables.c tables/dstar_enc_tables.c \
dec/decoder.c dec/smooth.c dec/enhance.c dec/synth_voiced.c dec/synth_unvoiced.c dec/synth_tone.c dec/conceal.c dec/dkern_float.c \
fec/golay.c fec/pn.c fec/interleave.c fec/stats.c \
enc/encoder.c enc/analysis.c enc/pitch.c enc/voicing_metric.c enc/kern_float.c enc/vad.c enc/ns.c enc/comfort.c enc/tone_detect.c enc/quant.c enc/frontend.c enc/ambe2_enc.c \
dstar/fec.c dstar/params.c dstar/decoder.c dstar/dstar_enc.c dstar/dstar_tone.c dstar/xc.c dstar/xcode.c dstar/xrev.c"
FILES=""
for f in $SRC; do FILES="$FILES vendor/xombe/$f"; done
docker run --rm -v "$ROOT":/work -w /work emscripten/emsdk:latest bash -lc "
set -e
mkdir -p build-cfg
cat > build-cfg/xombe_config.h <<'CFG'
#ifndef XOMBE_CONFIG_H
#define XOMBE_CONFIG_H
#define XOMBE_HAVE_ENCODER 1
#define XOMBE_HAVE_DSTAR 1
#define XOMBE_KERNELS_Q15 0
#define XOMBE_API
#endif
CFG
emcc wasm/shim.c $FILES -Ivendor/xombe/include -Ivendor/xombe -Ibuild-cfg \
  -O3 -std=c99 -sSTANDALONE_WASM=1 -sALLOW_MEMORY_GROWTH=0 \
  -sEXPORTED_FUNCTIONS='_js_frame_in,_js_frame_out,_js_pcm_in,_js_pcm_out,_js_dec_init,_js_dec_frame,_js_enc_init,_js_enc_delay,_js_enc_frame,_js_enc_flush' \
  -sEXPORTED_RUNTIME_METHODS='' --no-entry -o ambe.wasm
"
chmod 644 ambe.wasm
ls -l ambe.wasm
