//! Forward error correction primitives shared by the mode crates.

pub mod crc;
pub mod interleave;
pub mod lfsr;

pub use crc::{Crc, CrcParams};
pub use interleave::Interleaver;
pub use lfsr::Lfsr;
