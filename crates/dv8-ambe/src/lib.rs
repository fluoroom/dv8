//! # dv8-ambe
//!
//! AMBE and AMBE+2 voice coding for the dv8 engine, built on the MIT-licensed
//! [xombe](https://github.com/x0rro/xombe) C99 implementation (vendored under
//! `vendor/xombe`).
//!
//! * [`Codec::Dmr`] — AMBE+2 2450 as carried by DMR and YSF (72-bit channel
//!   frame with rate-33 FEC).
//! * [`Codec::DStar`] — AMBE 2400 as carried by D-STAR (72-bit channel frame
//!   with D-STAR FEC).
//!
//! Native builds link the C library (via `build.rs`). The `wasm32` build does
//! not need a C toolchain: the prebuilt, standalone `ambe.wasm` module is
//! exposed as [`AMBE_WASM`] for a frontend to instantiate.
//!
//! ```no_run
//! use dv8_ambe::{Codec, Encoder, Decoder};
//! let mut enc = Encoder::new(Codec::Dmr).unwrap();
//! let pcm = [0i16; 160];
//! let frame = enc.encode(&pcm);
//! let mut dec = Decoder::new(Codec::Dmr).unwrap();
//! if let Some(out) = dec.decode(&frame) {
//!     // 160 samples at 8 kHz
//!     let _ = out;
//! }
//! ```

#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

/// Prebuilt standalone AMBE wasm module (exports `memory` and the `js_*`
/// functions consumed by the reference web frontend).
pub const AMBE_WASM: &[u8] = include_bytes!("../ambe.wasm");

/// AMBE codec variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// AMBE+2 2450: DMR and Yaesu System Fusion.
    Dmr,
    /// AMBE 2400: D-STAR DV.
    DStar,
}

impl Codec {
    #[cfg(not(target_arch = "wasm32"))]
    fn as_c(self) -> i32 {
        match self {
            Self::Dmr => 0,
            Self::DStar => 1,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::Codec;
    use std::ffi::c_void;

    extern "C" {
        fn dv8_dec_new(codec: i32) -> *mut c_void;
        fn dv8_dec_frame(ctx: *mut c_void, input: *const u8, pcm: *mut i16) -> i32;
        fn dv8_dec_free(ctx: *mut c_void);

        fn dv8_enc_new(codec: i32) -> *mut c_void;
        fn dv8_enc_frame(ctx: *mut c_void, pcm: *const i16, out: *mut u8) -> i32;
        fn dv8_enc_flush(ctx: *mut c_void, out: *mut u8) -> i32;
        fn dv8_enc_delay(ctx: *mut c_void) -> i32;
        fn dv8_enc_free(ctx: *mut c_void);
    }

    /// Streaming AMBE decoder. Produces 160 samples at 8 kHz per frame.
    pub struct Decoder {
        ctx: *mut c_void,
    }

    impl Decoder {
        /// Create a decoder for `codec`.
        pub fn new(codec: Codec) -> Option<Self> {
            let ctx = unsafe { dv8_dec_new(codec.as_c()) };
            if ctx.is_null() {
                None
            } else {
                Some(Self { ctx })
            }
        }

        /// Decode one 9-byte (72-bit) channel frame.
        pub fn decode(&mut self, frame: &[u8; 9]) -> Option<[i16; 160]> {
            let mut pcm = [0i16; 160];
            let r = unsafe { dv8_dec_frame(self.ctx, frame.as_ptr(), pcm.as_mut_ptr()) };
            if r == 1 {
                Some(pcm)
            } else {
                None
            }
        }
    }

    impl Drop for Decoder {
        fn drop(&mut self) {
            unsafe { dv8_dec_free(self.ctx) };
        }
    }

    /// Streaming AMBE encoder. Accepts 160 samples at 8 kHz per call and
    /// emits one 9-byte frame, delayed by [`Encoder::delay`] frames.
    pub struct Encoder {
        ctx: *mut c_void,
    }

    impl Encoder {
        /// Create an encoder for `codec`.
        pub fn new(codec: Codec) -> Option<Self> {
            let ctx = unsafe { dv8_enc_new(codec.as_c()) };
            if ctx.is_null() {
                None
            } else {
                Some(Self { ctx })
            }
        }

        /// Encoder lookahead in 20 ms frames (3 for DMR/YSF, 4 for D-STAR).
        pub fn delay(&self) -> usize {
            unsafe { dv8_enc_delay(self.ctx).max(0) as usize }
        }

        /// Encode one 20 ms frame. Always returns a frame; the first
        /// [`Encoder::delay`] calls produce the codec's silence frame.
        pub fn encode(&mut self, pcm: &[i16; 160]) -> [u8; 9] {
            let mut out = [0u8; 9];
            unsafe {
                dv8_enc_frame(self.ctx, pcm.as_ptr(), out.as_mut_ptr());
            }
            out
        }

        /// Flush one delayed frame; call [`Encoder::delay`] times at the end
        /// of an over.
        pub fn flush(&mut self) -> [u8; 9] {
            let mut out = [0u8; 9];
            unsafe {
                dv8_enc_flush(self.ctx, out.as_mut_ptr());
            }
            out
        }
    }

    impl Drop for Encoder {
        fn drop(&mut self) {
            unsafe { dv8_enc_free(self.ctx) };
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{Decoder, Encoder};

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(phase: &mut usize) -> [i16; 160] {
        let mut pcm = [0i16; 160];
        for s in pcm.iter_mut() {
            *s = ((2.0 * std::f32::consts::PI * 500.0 * *phase as f32 / 8000.0).sin() * 7000.0)
                as i16;
            *phase += 1;
        }
        pcm
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dmr_roundtrip_has_audio() {
        roundtrip(Codec::Dmr);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dstar_roundtrip_has_audio() {
        roundtrip(Codec::DStar);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn roundtrip(codec: Codec) {
        let mut enc = Encoder::new(codec).expect("encoder");
        let mut dec = Decoder::new(codec).expect("decoder");
        let delay = enc.delay();
        let mut phase = 0usize;
        let mut frames = Vec::new();
        for _ in 0..50 {
            frames.push(enc.encode(&tone(&mut phase)));
        }
        for _ in 0..delay {
            frames.push(enc.flush());
        }
        let mut rms = 0.0f32;
        for f in &frames {
            if let Some(pcm) = dec.decode(f) {
                let e: f32 = pcm.iter().map(|&v| (v as f32) * (v as f32)).sum();
                rms = rms.max((e / 160.0).sqrt());
            }
        }
        assert!(rms > 500.0, "decoded rms {rms}");
    }

    /// A marginal but correctable DMR frame must still play. Air bits 0, 4 and
    /// 8 are C0 bits and 2, 6 and 10 are C1 bits; flipping them gives the
    /// 3+3 corrected errors that real discriminator captures show. The stock
    /// xombe error rule treated that as a bad frame and muted after three in a
    /// row; the local patch only rejects uncorrectable words.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn correctable_errors_still_play() {
        let mut enc = Encoder::new(Codec::Dmr).expect("encoder");
        let mut dec = Decoder::new(Codec::Dmr).expect("decoder");
        let delay = enc.delay();
        let mut phase = 0usize;
        let mut frames = Vec::new();
        for _ in 0..(delay + 20) {
            frames.push(enc.encode(&tone(&mut phase)));
        }
        let mut frame = frames[delay + 10];
        for bit in [0usize, 4, 8, 2, 6, 10] {
            frame[bit / 8] ^= 1 << (7 - (bit % 8));
        }
        let mut last_rms = 0.0f32;
        for _ in 0..5 {
            if let Some(pcm) = dec.decode(&frame) {
                let e: f32 = pcm.iter().map(|&v| (v as f32) * (v as f32)).sum();
                last_rms = (e / 160.0).sqrt();
            }
        }
        assert!(last_rms > 100.0, "correctable frame muted, rms {last_rms}");
    }

    #[test]
    fn wasm_asset_is_present() {
        assert!(AMBE_WASM.len() > 50_000);
        assert_eq!(&AMBE_WASM[..4], b"\0asm");
    }
}
