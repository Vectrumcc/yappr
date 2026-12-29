//! How loud a recording is, for the moving dots.

use crate::audio;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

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
}
