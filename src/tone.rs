//! A sound to try the engine with, made by the app itself.
//!
//! The test app has no library yet. It writes this as a WAV file and plays
//! the file, so the sound goes the whole way a song goes: read from disk,
//! decoded, through the engine's chain, converted to the output's rate.

use std::f32::consts::TAU;
use std::io::{self, Write as _};
use std::path::Path;

pub const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const BITS: u16 = 16;

/// A soft major chord that swells and ebbs, and drifts slowly from one ear
/// to the other, so that a break in it, a wrong speed or swapped sides can
/// be heard. Sixteen-bit stereo at 44.1 kHz.
pub fn write(path: &Path, seconds: u32) -> io::Result<()> {
    let frames = RATE * seconds;
    let bytes = frames * u32::from(CHANNELS) * u32::from(BITS / 8);
    let mut out = Vec::with_capacity(44 + bytes as usize);

    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // plain PCM
    out.extend_from_slice(&CHANNELS.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * u32::from(CHANNELS) * u32::from(BITS / 8)).to_le_bytes());
    out.extend_from_slice(&(CHANNELS * (BITS / 8)).to_le_bytes());
    out.extend_from_slice(&BITS.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());

    // A, C sharp and E above it.
    let notes = [220.0_f32, 277.18, 329.63];
    let edge = RATE as f32 * 0.05;
    for frame in 0..frames {
        let t = frame as f32 / RATE as f32;
        let chord: f32 = notes.iter().map(|hz| (TAU * hz * t).sin()).sum::<f32>() / notes.len() as f32;
        let swell = 0.65 + 0.35 * (TAU * 0.25 * t).sin();
        // Faded in and out over a twentieth of a second, so neither end clicks.
        let fade = (frame as f32 / edge).min((frames - frame) as f32 / edge).min(1.0);
        let level = 0.25 * chord * swell * fade;
        let side = 0.5 + 0.35 * (TAU * 0.1 * t).sin();
        for share in [1.0 - side, side] {
            let sample = (level * share * 2.0 * f32::from(i16::MAX)) as i16;
            out.extend_from_slice(&sample.to_le_bytes());
        }
    }

    let mut file = std::fs::File::create(path)?;
    file.write_all(&out)?;
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tone_is_a_stereo_wav_of_the_length_asked_for() {
        let path = std::env::temp_dir().join(format!("symphh-mobile-tone-{}.wav", std::process::id()));
        write(&path, 2).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();

        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2, "two channels");
        assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 44_100);
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16, "sixteen bits");
        // Two seconds of two channels of two bytes, after a header of 44.
        assert_eq!(bytes.len(), 44 + 2 * 44_100 * 2 * 2);
        assert_eq!(u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize, bytes.len() - 44);
    }

    #[test]
    fn the_tone_neither_clips_nor_starts_with_a_click() {
        let path = std::env::temp_dir().join(format!("symphh-mobile-tone-level-{}.wav", std::process::id()));
        write(&path, 1).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();

        let samples: Vec<i16> = bytes[44..].chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
        let loudest = samples.iter().map(|sample| sample.unsigned_abs()).max().unwrap();
        assert!(loudest > 2_000, "it can be heard: {loudest}");
        assert!(loudest < 20_000, "it stays well under full scale: {loudest}");
        assert!(samples[0].unsigned_abs() < 50 && samples[1].unsigned_abs() < 50, "it starts from silence");
    }
}
