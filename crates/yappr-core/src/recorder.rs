//! The microphone.

use crate::audio;
use anyhow::{Context, Result};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

pub type OnAudio = Box<dyn FnMut(&[f32]) + Send>;
pub type OnLost = Box<dyn FnOnce() + Send>;

/// Something that hears. Both calls may take a moment, so they never run on
/// the thread that draws.
pub trait Microphone: Send {
    /// Starts sending 16 kHz mono audio. `on_lost` is called at most once,
    /// when the microphone disappears.
    fn start(&mut self, device: Option<&str>, on_audio: OnAudio, on_lost: OnLost) -> Result<()>;
    /// After this returns nothing more arrives.
    fn stop(&mut self);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Microphones to choose from. Monitors of speakers aren't microphones.
pub fn devices() -> Vec<Device> {
    match handy_recorder::list_input_devices() {
        Ok(found) => found
            .into_iter()
            .filter(|d| !d.is_monitor)
            .map(|d| Device {
                id: d.id,
                name: d.name,
                is_default: d.is_default,
            })
            .collect(),
        Err(e) => {
            log::warn!("the microphones can't be listed: {e}");
            Vec::new()
        }
    }
}

struct Sink(OnAudio);

impl handy_recorder::Sink for Sink {
    fn process_chunk(&mut self, chunk: handy_recorder::AudioChunk<'_>) {
        (self.0)(&chunk.samples[..chunk.valid_frames * chunk.channels as usize]);
    }
}

/// The real thing. It's only open while recording.
#[derive(Default)]
pub struct SystemMicrophone(Option<handy_recorder::Recorder<Sink>>);

impl Microphone for SystemMicrophone {
    fn start(&mut self, device: Option<&str>, on_audio: OnAudio, on_lost: OnLost) -> Result<()> {
        self.stop();
        // Settings taken over from the old app have a name, not an id.
        let device = device.and_then(|wanted| {
            let found = devices()
                .into_iter()
                .find(|d| d.id == wanted || d.name == wanted);
            if found.is_none() {
                log::warn!("the chosen microphone isn't connected; using the default one");
            }
            found.map(|d| d.id)
        });
        let config = handy_recorder::RecorderConfig {
            device,
            ..handy_recorder::RecorderConfig::speech()
        };
        let recorder = handy_recorder::Recorder::open_with_failure_handler(config, move |e| {
            log::warn!("the microphone stopped: {e}");
            on_lost();
        })?;
        recorder
            .start(Sink(on_audio))
            .map_err(handy_recorder::Error::from)?;
        self.0 = Some(recorder);
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(recorder) = self.0.take() {
            if let Err(e) = recorder.stop() {
                log::warn!("the recording didn't end cleanly: {e}");
            }
            if let Err(e) = recorder.close() {
                log::warn!("the microphone didn't close cleanly: {e}");
            }
        }
    }
}

/// Plays a WAV file as if someone spoke it, for tests without a microphone.
#[derive(Default)]
pub struct FileMicrophone {
    path: std::path::PathBuf,
    /// Read in advance, so that recording starts at once.
    pcm: Option<Arc<Vec<f32>>>,
    running: Option<(
        Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    )>,
}

impl FileMicrophone {
    pub fn new(path: std::path::PathBuf) -> Self {
        let pcm = audio::read_wav(&path).ok().map(Arc::new);
        Self {
            path,
            pcm,
            running: None,
        }
    }
}

impl Microphone for FileMicrophone {
    fn start(&mut self, _: Option<&str>, mut on_audio: OnAudio, on_lost: OnLost) -> Result<()> {
        use std::sync::atomic::{AtomicBool, Ordering};
        self.stop();
        let pcm = self.pcm.clone().context("there is no such recording")?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        // A file named "...-unplugged.wav" ends like a pulled cable.
        let unplugged = self
            .path
            .file_stem()
            .is_some_and(|s| s.to_string_lossy().ends_with("-unplugged"));
        let thread = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let chunk = audio::samples(0.03);
            let silence = vec![0.; chunk];
            for n in 0.. {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                match pcm.chunks(chunk).nth(n) {
                    Some(samples) => on_audio(samples),
                    None if unplugged => return on_lost(),
                    None => on_audio(&silence),
                }
                let due = Duration::from_millis(30) * (n as u32 + 1);
                std::thread::sleep(due.saturating_sub(started.elapsed()));
            }
        });
        self.running = Some((stop, thread));
        Ok(())
    }

    fn stop(&mut self) {
        if let Some((stop, thread)) = self.running.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = thread.join();
        }
    }
}

/// How loud it was lately, for the dots. Sixteen levels per second.
#[derive(Clone, Default)]
pub struct Levels(Arc<Mutex<Meter>>);

#[derive(Default)]
struct Meter {
    pending: Vec<f32>,
    levels: VecDeque<f32>,
    /// How many levels there have been in total.
    count: u64,
}

pub const LEVELS_PER_SECOND: usize = 16;
const KEPT: usize = 64;

impl Levels {
    fn lock(&self) -> MutexGuard<'_, Meter> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn clear(&self) {
        *self.lock() = Meter::default();
    }

    pub fn push(&self, pcm: &[f32]) {
        let meter = &mut *self.lock();
        meter.pending.extend_from_slice(pcm);
        let window = audio::SAMPLE_RATE as usize / LEVELS_PER_SECOND;
        while meter.pending.len() >= window {
            let level = level(&meter.pending[..window]);
            meter.pending.drain(..window);
            meter.levels.push_front(level);
            meter.levels.truncate(KEPT);
            meter.count += 1;
        }
    }

    /// The total number of levels so far, and the last ones, newest first.
    pub fn recent(&self) -> (u64, Vec<f32>) {
        let meter = self.lock();
        (meter.count, meter.levels.iter().copied().collect())
    }

    /// Whether anything louder than a quiet room came in.
    pub fn heard_something(&self) -> bool {
        self.lock().levels.iter().any(|l| *l > 0.17)
    }
}

/// 0.05 for a quiet room up to 1.15 for shouting.
fn level(pcm: &[f32]) -> f32 {
    let mean = pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len().max(1) as f32;
    let decibels = 10. * mean.max(1e-10).log10();
    // Speech at a desk is around -40 to -18 dB.
    // The curve keeps loud and quiet syllables apart.
    let loud = ((decibels + 52.) / 38.).max(0.);
    (0.05 + loud.powf(1.6)).min(1.15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_the_voice() {
        let levels = Levels::default();
        levels.push(&vec![0.; 16_000]);
        assert_eq!(levels.recent().0, 16);
        assert!(!levels.heard_something());
        let tone: Vec<f32> = (0..8_000).map(|n| (n as f32 * 0.1).sin() * 0.1).collect();
        for chunk in tone.chunks(480) {
            levels.push(chunk);
        }
        let (count, recent) = levels.recent();
        assert_eq!((count, recent.len()), (24, 24));
        assert!(
            recent[..8].iter().all(|l| (0.4..1.15).contains(l)),
            "{recent:?}"
        );
        assert_eq!(recent[8], 0.05);
        assert!(levels.heard_something());
        levels.clear();
        assert_eq!(levels.recent(), (0, vec![]));
    }

    #[test]
    fn nothing_arrives_after_stopping() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/speech/jfk.wav");
        let mut mic = FileMicrophone::new(path);
        let heard = Arc::new(Mutex::new(0));
        let counter = heard.clone();
        let count = move |pcm: &[f32]| *counter.lock().unwrap() += pcm.len();
        mic.start(None, Box::new(count), Box::new(|| {})).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        mic.stop();
        let after = *heard.lock().unwrap();
        assert!(after >= 480);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(*heard.lock().unwrap(), after);
    }
}
