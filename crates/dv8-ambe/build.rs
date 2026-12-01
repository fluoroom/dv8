use std::env;
use std::fs;
use std::path::PathBuf;

const SOURCES: &[&str] = &[
    "common/bits.c",
    "common/params.c",
    "common/tone_table.c",
    "common/version.c",
    "common/voicing.c",
    "common/cquant.c",
    "dsp/fft.c",
    "dsp/window.c",
    "dsp/biquad.c",
    "dsp/lcg.c",
    "tables/tables.c",
    "tables/dsp_tables.c",
    "tables/cq_q15_tables.c",
    "tables/dstar_tables.c",
    "tables/dstar_enc_tables.c",
    "dec/decoder.c",
    "dec/smooth.c",
    "dec/enhance.c",
    "dec/synth_voiced.c",
    "dec/synth_unvoiced.c",
    "dec/synth_tone.c",
    "dec/conceal.c",
    "dec/dkern_float.c",
    "fec/golay.c",
    "fec/pn.c",
    "fec/interleave.c",
    "fec/stats.c",
    "enc/encoder.c",
    "enc/analysis.c",
    "enc/pitch.c",
    "enc/voicing_metric.c",
    "enc/kern_float.c",
    "enc/vad.c",
    "enc/ns.c",
    "enc/comfort.c",
    "enc/tone_detect.c",
    "enc/quant.c",
    "enc/frontend.c",
    "enc/ambe2_enc.c",
    "dstar/fec.c",
    "dstar/params.c",
    "dstar/decoder.c",
    "dstar/dstar_enc.c",
    "dstar/dstar_tone.c",
    "dstar/xc.c",
    "dstar/xcode.c",
    "dstar/xrev.c",
];

fn main() {
    let target = env::var("TARGET").unwrap_or_default();
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor = manifest.join("vendor/xombe");
    println!("cargo:rerun-if-changed={}", vendor.display());
    println!("cargo:rerun-if-changed=native/shim.c");

    // The wasm frontend uses the prebuilt AMBE module exported by
    // `AMBE_WASM`; no C toolchain is needed for wasm32.
    if target.contains("wasm32") {
        return;
    }

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let cfg_dir = out.join("xombe_include");
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::write(
        cfg_dir.join("xombe_config.h"),
        "#ifndef XOMBE_CONFIG_H\n#define XOMBE_CONFIG_H\n\
         #define XOMBE_HAVE_ENCODER 1\n\
         #define XOMBE_HAVE_DSTAR 1\n\
         #define XOMBE_KERNELS_Q15 0\n\
         #define XOMBE_API\n\
         #endif\n",
    )
    .unwrap();

    let mut build = cc::Build::new();
    build
        .std("c99")
        .flag_if_supported("-O3")
        .warnings(false)
        .include(vendor.join("include"))
        .include(&vendor)
        .include(&cfg_dir)
        .file(manifest.join("native/shim.c"))
        .files(SOURCES.iter().map(|s| vendor.join(s)));
    build.compile("xombe");
    println!("cargo:rustc-link-lib=m");
}
