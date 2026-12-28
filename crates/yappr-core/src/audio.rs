//! Audio as the rest of the app sees it: 16 kHz, mono, `f32` in `[-1, 1]`.

use anyhow::{Context, Result, bail};
use std::path::Path;

pub const SAMPLE_RATE: u32 = 16_000;

/// How many samples `seconds` of audio take.
pub fn samples(seconds: f64) -> usize {
    (seconds * f64::from(SAMPLE_RATE)) as usize
}

pub fn seconds(samples: usize) -> f64 {
    samples as f64 / f64::from(SAMPLE_RATE)
}

/// Reads a WAV file of any common format and converts it to 16 kHz mono.
pub fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let reader =
        hound::WavReader::open(path).with_context(|| format!("can't open {}", path.display()))?;
    decode_wav(reader)
}

/// The same for a file that is already in memory.
pub fn parse_wav(bytes: &[u8]) -> Result<Vec<f32>> {
    decode_wav(hound::WavReader::new(bytes)?)
}

fn decode_wav<R: std::io::Read>(mut reader: hound::WavReader<R>) -> Result<Vec<f32>> {
    let spec = reader.spec();
    if spec.channels == 0 || spec.sample_rate == 0 {
        bail!("the WAV file has no audio format");
    }
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|s| s as f32 * scale))
                .collect::<Result<_, _>>()?
        }
    };
    let channels = usize::from(spec.channels);
    let mono: Vec<f32> = interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();
    Ok(resample(&mono, spec.sample_rate, SAMPLE_RATE))
}

/// Windowed-sinc resampling, for files only. Live audio is resampled by the
/// recorder.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    const HALF_WIDTH: f64 = 16.0;
    let ratio = f64::from(to) / f64::from(from);
    let cutoff = ratio.min(1.0);
    let reach = HALF_WIDTH / cutoff;
    let length = (input.len() as f64 * ratio).floor() as usize;
    (0..length)
        .map(|n| {
            let centre = n as f64 / ratio;
            let first = (centre - reach).ceil().max(0.0) as usize;
            let last = ((centre + reach).floor() as usize).min(input.len() - 1);
            let (mut sum, mut weight) = (0.0, 0.0);
            for (i, sample) in input.iter().enumerate().take(last + 1).skip(first) {
                let x = i as f64 - centre;
                let window = 0.5 + 0.5 * (std::f64::consts::PI * x / reach).cos();
                let w = sinc(x * cutoff) * window;
                sum += w * f64::from(*sample);
                weight += w;
            }
            (sum / weight) as f32
        })
        .collect()
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// Writes 16 kHz mono 16-bit PCM.
pub fn write_wav(path: &Path, pcm: &[f32]) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .with_context(|| format!("can't write {}", path.display()))?;
    for s in to_i16(pcm) {
        writer.write_sample(s)?;
    }
    writer.finalize()?;
    Ok(())
}

pub fn to_i16(pcm: &[f32]) -> impl Iterator<Item = i16> + '_ {
    pcm.iter()
        .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16)
}

pub fn from_i16(s: i16) -> f32 {
    f32::from(s) / f32::from(i16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_the_length_and_the_tone() {
        let tone: Vec<f32> = (0..48_000)
            .map(|n| (2.0 * std::f32::consts::PI * 440.0 * n as f32 / 48_000.0).sin())
            .collect();
        let out = resample(&tone, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
        for (n, s) in out.iter().enumerate().skip(100).take(15_000) {
            let want = (2.0 * std::f32::consts::PI * 440.0 * n as f32 / 16_000.0).sin();
            assert!((s - want).abs() < 0.02, "sample {n}: {s} instead of {want}");
        }
    }

    #[test]
    fn sixteen_bit_audio_survives_a_round_trip() {
        for s in [i16::MIN + 1, -1, 0, 1, 1234, i16::MAX] {
            assert_eq!(to_i16(&[from_i16(s)]).next(), Some(s));
        }
    }

    #[test]
    fn a_wav_file_is_read_back_as_written() {
        let path = std::env::temp_dir().join(format!("yappr-wav-{}.wav", std::process::id()));
        let pcm: Vec<f32> = (0..1600).map(|n| (n as f32 / 50.0).sin() * 0.5).collect();
        write_wav(&path, &pcm).unwrap();
        let back = read_wav(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(back.len(), pcm.len());
        assert!(back.iter().zip(&pcm).all(|(a, b)| (a - b).abs() < 1e-3));
    }
}
