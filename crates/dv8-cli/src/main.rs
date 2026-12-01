//! dv8 native CLI.
//!
//! Proves the engine is not wedged into the web page: the same `dv8-m17`,
//! `dv8-dmr` and `dv8-dstar` crates generate and decode 48 kHz modulator audio
//! here. Live sound-card and serial integration belongs to a frontend; this
//! binary deliberately stays dependency-light and works on files.
//!
//! ```text
//! dv8 selftest
//! dv8 mod --mode m17 --out burst.wav --seconds 3
//! dv8 demod --mode m17 --in burst.wav
//! ```

use std::env;
use std::fs::File;
use std::io::BufWriter;

use dv8_core::event::{Codec, DvMode, RxEvent, TxPayload, VoiceFrame};
use dv8_core::{Receiver, Transmitter};
use dv8_dmr::{DmrConfig, DmrReceiver, DmrTransmitter};
use dv8_dstar::{DStarConfig, DStarReceiver, DStarTransmitter};
use dv8_m17::{M17Config, M17Receiver, M17Transmitter};
use dv8_ysf::{YsfConfig, YsfReceiver, YsfTransmitter};

const SILENCE_DMR: [u8; 9] = [0xB9, 0xE8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2A, 0x6B];
const SILENCE_DSTAR: [u8; 9] = [0x9E, 0x8D, 0x32, 0x88, 0x26, 0x1A, 0x3F, 0x61, 0xE8];
const SILENCE_YSF: [u8; 9] = [0xB9, 0xE8, 0x81, 0x52, 0x61, 0x73, 0x00, 0x2A, 0x6B];

fn usage() {
    eprintln!(
        "dv8 {}\n\
         usage:\n\
         \x20 dv8 selftest\n\
         \x20 dv8 mod --mode m17|dmr|dstar|ysf --out FILE.wav [--seconds N] [--gain 0..1]\n\
         \x20 dv8 demod --mode m17|dmr|dstar|ysf --in FILE.wav [--verbose]\n\
         \x20 dv8 loopback --mode m17|dmr|dstar|ysf [--seconds N]\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        usage();
        std::process::exit(2);
    }
    let result = match args[1].as_str() {
        "selftest" => selftest(),
        "mod" => cmd_mod(&args[2..]),
        "demod" => cmd_demod(&args[2..]),
        "loopback" => cmd_loopback(&args[2..]),
        "-h" | "--help" | "help" => {
            usage();
            Ok(())
        }
        other => {
            eprintln!("unknown command: {other}");
            usage();
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn parse_opt<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == name {
            return args.get(i + 1).map(|s| s.as_str());
        }
        i += 1;
    }
    None
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn parse_mode(args: &[String]) -> DvMode {
    match parse_opt(args, "--mode").unwrap_or("m17") {
        "m17" | "M17" => DvMode::M17,
        "dmr" | "DMR" => DvMode::Dmr,
        "dstar" | "d-star" | "DSTAR" => DvMode::DStar,
        "ysf" | "c4fm" | "fusion" => DvMode::Ysf,
        m => {
            eprintln!("unknown mode: {m}");
            std::process::exit(2);
        }
    }
}

// ------------------------------------------------------------------ selftest

fn selftest() -> Result<(), String> {
    let mut ok = true;
    for mode in [DvMode::M17, DvMode::Dmr, DvMode::DStar, DvMode::Ysf] {
        let (headers, voices) = loopback(mode, 6.0)?;
        let pass = headers > 0 && voices > 0;
        ok &= pass;
        println!(
            "{:<7} {}  headers {:>3}  voice {:>4}",
            format!("{mode:?}"),
            if pass { "PASS" } else { "FAIL" },
            headers,
            voices
        );
    }
    if ok {
        println!("all modes round-trip through the modem, FEC and framing");
        Ok(())
    } else {
        Err("one or more modes failed".into())
    }
}

/// Generate a transmission in memory and feed it back into the receiver.
fn loopback(mode: DvMode, seconds: f32) -> Result<(u32, u32), String> {
    let blocks = (seconds * 48_000.0 / 960.0) as usize;
    let mut chunk = vec![0.0f32; 960];
    let mut events: Vec<RxEvent> = Vec::new();
    let (headers, voices);

    match mode {
        DvMode::M17 => {
            let mut tx = M17Transmitter::new(M17Config::default());
            let mut rx = M17Receiver::new();
            tx.set_gain(0.5);
            tx.key(true);
            let mut codec = codec2::Codec2::new(codec2::Codec2Mode::MODE_3200);
            let mut dump = Vec::new();
            for _ in 0..blocks {
                let pcm: Vec<i16> = (0..160)
                    .map(|i| {
                        ((2.0 * std::f32::consts::PI * 400.0 * i as f32 / 8000.0).sin() * 7000.0)
                            as i16
                    })
                    .collect();
                let mut bits = [0u8; 8];
                codec.encode(&mut bits, &pcm);
                let mut v = VoiceFrame::empty(DvMode::M17, Codec::Codec2_3200);
                v.bits = 64;
                v.data[..8].copy_from_slice(&bits);
                let _ = tx.push(TxPayload::Voice(v));
                tx.pull(&mut chunk);
                dump.extend_from_slice(&chunk);
                rx.process(&chunk, &mut events);
            }
            let _ = tx.push(TxPayload::End);
            for _ in 0..60 {
                tx.pull(&mut chunk);
                dump.extend_from_slice(&chunk);
                rx.process(&chunk, &mut events);
            }
            if let Ok(path) = std::env::var("DV8_DUMP_WAV") {
                write_wav(&path, &dump)?;
            }
        }
        DvMode::Dmr => {
            let mut tx = DmrTransmitter::new(DmrConfig::default());
            let mut rx = DmrReceiver::new();
            tx.set_gain(0.5);
            tx.key(true);
            for _ in 0..blocks {
                for _ in 0..3 {
                    let mut v = VoiceFrame::empty(DvMode::Dmr, Codec::Ambe72);
                    v.bits = 72;
                    v.data[..9].copy_from_slice(&SILENCE_DMR);
                    tx.push(TxPayload::Voice(v)).map_err(|e| e.to_string())?;
                }
                tx.pull(&mut chunk);
                rx.process(&chunk, &mut events);
            }
            let _ = tx.push(TxPayload::End);
            for _ in 0..60 {
                tx.pull(&mut chunk);
                rx.process(&chunk, &mut events);
            }
        }
        DvMode::DStar => {
            let mut tx = DStarTransmitter::new(DStarConfig::default());
            let mut rx = DStarReceiver::new();
            tx.set_gain(0.5);
            tx.key(true);
            for _ in 0..blocks {
                let mut v = VoiceFrame::empty(DvMode::DStar, Codec::Ambe72);
                v.bits = 72;
                v.data[..9].copy_from_slice(&SILENCE_DSTAR);
                tx.push(TxPayload::Voice(v)).map_err(|e| e.to_string())?;
                tx.pull(&mut chunk);
                rx.process(&chunk, &mut events);
            }
            let _ = tx.push(TxPayload::End);
            for _ in 0..60 {
                tx.pull(&mut chunk);
                rx.process(&chunk, &mut events);
            }
        }
        DvMode::Ysf => {
            let mut tx = YsfTransmitter::new(YsfConfig::default());
            let mut rx = YsfReceiver::new();
            tx.set_gain(0.5);
            tx.key(true);
            for _ in 0..blocks {
                let mut v = VoiceFrame::empty(DvMode::Ysf, Codec::Ambe72);
                v.bits = 72;
                v.data[..9].copy_from_slice(&SILENCE_YSF);
                let _ = tx.push(TxPayload::Voice(v));
                tx.pull(&mut chunk);
                rx.process(&chunk, &mut events);
            }
            let _ = tx.push(TxPayload::End);
            for _ in 0..60 {
                tx.pull(&mut chunk);
                rx.process(&chunk, &mut events);
            }
        }
        DvMode::P25 => return Err("P25 is not implemented".into()),
    }

    headers = events
        .iter()
        .filter(|e| matches!(e, RxEvent::Header(_)))
        .count() as u32;
    voices = events
        .iter()
        .filter(|e| matches!(e, RxEvent::Voice(_)))
        .count() as u32;
    let _ = rx_status_note(mode, &events);
    Ok((headers, voices))
}

fn rx_status_note(mode: DvMode, events: &[RxEvent]) -> u32 {
    let errors = events
        .iter()
        .filter(|e| matches!(e, RxEvent::FrameError { .. }))
        .count();
    if errors > 0 {
        eprintln!("{mode:?}: {errors} frame errors");
    }
    errors as u32
}

// ------------------------------------------------------------------ modulate

fn cmd_mod(args: &[String]) -> Result<(), String> {
    let mode = parse_mode(args);
    let out = parse_opt(args, "--out").ok_or("--out is required")?;
    let seconds: f32 = parse_opt(args, "--seconds")
        .unwrap_or("3")
        .parse()
        .map_err(|_| "bad --seconds")?;
    let gain: f32 = parse_opt(args, "--gain")
        .unwrap_or("0.5")
        .parse()
        .map_err(|_| "bad --gain")?;
    let total = (seconds * 48_000.0) as usize;

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let file = File::create(out).map_err(|e| e.to_string())?;
    let mut writer =
        hound::WavWriter::new(BufWriter::new(file), spec).map_err(|e| e.to_string())?;

    let mut chunk = vec![0.0f32; 960];
    let mut written = 0usize;
    match mode {
        DvMode::M17 => {
            let mut tx = M17Transmitter::new(M17Config::default());
            tx.set_gain(gain);
            tx.key(true);
            let mut codec = codec2::Codec2::new(codec2::Codec2Mode::MODE_3200);
            while written < total {
                let pcm: Vec<i16> = (0..160)
                    .map(|i| {
                        ((2.0 * std::f32::consts::PI * 400.0 * i as f32 / 8000.0).sin() * 8000.0)
                            as i16
                    })
                    .collect();
                let mut bits = [0u8; 8];
                codec.encode(&mut bits, &pcm);
                let mut v = VoiceFrame::empty(DvMode::M17, Codec::Codec2_3200);
                v.bits = 64;
                v.data[..8].copy_from_slice(&bits);
                let _ = tx.push(TxPayload::Voice(v));
                tx.pull(&mut chunk);
                write_i16(&mut writer, &chunk)?;
                written += chunk.len();
            }
        }
        DvMode::Dmr => {
            let mut tx = DmrTransmitter::new(DmrConfig::default());
            tx.set_gain(gain);
            tx.key(true);
            while written < total {
                for _ in 0..3 {
                    let mut v = VoiceFrame::empty(DvMode::Dmr, Codec::Ambe72);
                    v.bits = 72;
                    v.data[..9].copy_from_slice(&SILENCE_DMR);
                    let _ = tx.push(TxPayload::Voice(v));
                }
                tx.pull(&mut chunk);
                write_i16(&mut writer, &chunk)?;
                written += chunk.len();
            }
        }
        DvMode::DStar => {
            let mut tx = DStarTransmitter::new(DStarConfig::default());
            tx.set_gain(gain);
            tx.key(true);
            while written < total {
                let mut v = VoiceFrame::empty(DvMode::DStar, Codec::Ambe72);
                v.bits = 72;
                v.data[..9].copy_from_slice(&SILENCE_DSTAR);
                let _ = tx.push(TxPayload::Voice(v));
                tx.pull(&mut chunk);
                write_i16(&mut writer, &chunk)?;
                written += chunk.len();
            }
        }
        DvMode::Ysf => {
            let mut tx = YsfTransmitter::new(YsfConfig::default());
            tx.set_gain(gain);
            tx.key(true);
            while written < total {
                let mut v = VoiceFrame::empty(DvMode::Ysf, Codec::Ambe72);
                v.bits = 72;
                v.data[..9].copy_from_slice(&SILENCE_YSF);
                let _ = tx.push(TxPayload::Voice(v));
                tx.pull(&mut chunk);
                write_i16(&mut writer, &chunk)?;
                written += chunk.len();
            }
        }
        DvMode::P25 => return Err("P25 is not implemented".into()),
    }
    writer.finalize().map_err(|e| e.to_string())?;
    println!("wrote {out}: {seconds:.2}s, {mode:?}, gain {gain:.2}");
    Ok(())
}

fn write_wav(path: &str, samples: &[f32]) -> Result<(), String> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for &s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16)
            .map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())?;
    Ok(())
}

fn write_i16<W: std::io::Write + std::io::Seek>(
    w: &mut hound::WavWriter<W>,
    samples: &[f32],
) -> Result<(), String> {
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        w.write_sample(v).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ------------------------------------------------------------------ demodulate

fn cmd_demod(args: &[String]) -> Result<(), String> {
    let mode = parse_mode(args);
    let input = parse_opt(args, "--in").ok_or("--in is required")?;
    let verbose = has_flag(args, "--verbose");
    let mut reader = hound::WavReader::open(input).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    if spec.sample_rate != 48_000 {
        return Err(format!("expected 48 kHz WAV, got {}", spec.sample_rate));
    }
    let mut samples: Vec<f32> = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Int => {
            let max = (1i32 << (spec.bits_per_sample - 1)) as f32;
            for s in reader.samples::<i32>() {
                samples.push(s.map_err(|e| e.to_string())? as f32 / max);
            }
        }
        hound::SampleFormat::Float => {
            for s in reader.samples::<f32>() {
                samples.push(s.map_err(|e| e.to_string())?);
            }
        }
    }
    if spec.channels > 1 {
        let ch = spec.channels as usize;
        samples = samples.chunks(ch).map(|c| c[0]).collect();
    }

    let mut events: Vec<RxEvent> = Vec::new();
    match mode {
        DvMode::M17 => {
            let mut rx = M17Receiver::new();
            for chunk in samples.chunks(480) {
                rx.process(chunk, &mut events);
            }
            println!("{:?}", rx.status());
        }
        DvMode::Dmr => {
            let mut rx = DmrReceiver::new();
            for chunk in samples.chunks(480) {
                rx.process(chunk, &mut events);
            }
            println!("{:?}", rx.status());
        }
        DvMode::DStar => {
            let mut rx = DStarReceiver::new();
            for chunk in samples.chunks(480) {
                rx.process(chunk, &mut events);
            }
            println!("{:?}", rx.status());
        }
        DvMode::Ysf => {
            let mut rx = YsfReceiver::new();
            for chunk in samples.chunks(480) {
                rx.process(chunk, &mut events);
            }
            println!("{:?}", rx.status());
        }
        DvMode::P25 => return Err("P25 is not implemented".into()),
    }

    let headers = events
        .iter()
        .filter(|e| matches!(e, RxEvent::Header(_)))
        .count();
    let voices = events
        .iter()
        .filter(|e| matches!(e, RxEvent::Voice(_)))
        .count();
    println!(
        "decoded: {headers} headers, {voices} voice frames, {} events",
        events.len()
    );
    if verbose {
        for e in &events {
            println!("{e:?}");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ loopback

fn cmd_loopback(args: &[String]) -> Result<(), String> {
    let mode = parse_mode(args);
    let seconds: f32 = parse_opt(args, "--seconds")
        .unwrap_or("4")
        .parse()
        .map_err(|_| "bad --seconds")?;
    let (h, v) = loopback(mode, seconds)?;
    println!("{mode:?}: {h} headers, {v} voice frames");
    if h > 0 && v > 0 {
        Ok(())
    } else {
        Err("no frames decoded".into())
    }
}
