//! A recording while it grows. The microphone fills it, and whoever
//! transcribes reads along, so a paired computer already has the audio when
//! the key is released.

use crate::audio;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

type Listener = Box<dyn Fn() + Send>;
type WhenFinished = Box<dyn FnOnce(Arc<Vec<f32>>) + Send>;

#[derive(Default)]
struct Inner {
    pcm: Arc<Vec<f32>>,
    finished: bool,
    listeners: Vec<Listener>,
    when_finished: Vec<WhenFinished>,
}

#[derive(Default)]
pub struct Recording(Mutex<Inner>);

impl Recording {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// One that is already complete.
    pub fn complete(pcm: Vec<f32>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Inner {
            pcm: Arc::new(pcm),
            finished: true,
            ..Inner::default()
        })))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, pcm: &[f32]) {
        let mut inner = self.lock();
        if !inner.finished {
            Arc::make_mut(&mut inner.pcm).extend_from_slice(pcm);
            inner.listeners.iter().for_each(|l| l());
        }
    }

    pub fn finish(&self) {
        let mut inner = self.lock();
        if inner.finished {
            return;
        }
        inner.finished = true;
        inner.listeners.iter().for_each(|l| l());
        inner.listeners.clear();
        let waiting = std::mem::take(&mut inner.when_finished);
        let pcm = inner.pcm.clone();
        drop(inner);
        waiting.into_iter().for_each(|f| f(pcm.clone()));
    }

    /// Hands over the whole recording once it is complete.
    pub fn when_finished(&self, f: impl FnOnce(Arc<Vec<f32>>) + Send + 'static) {
        let mut inner = self.lock();
        if inner.finished {
            let pcm = inner.pcm.clone();
            drop(inner);
            f(pcm);
        } else {
            inner.when_finished.push(Box::new(f));
        }
    }

    pub fn is_finished(&self) -> bool {
        self.lock().finished
    }

    pub fn length(&self) -> Duration {
        Duration::from_secs_f64(audio::seconds(self.lock().pcm.len()))
    }

    /// Everything so far.
    pub fn pcm(&self) -> Arc<Vec<f32>> {
        self.lock().pcm.clone()
    }

    /// Up to `limit` samples from `start` on, and whether that is the end.
    pub fn read(&self, start: usize, limit: usize) -> (Vec<f32>, bool) {
        let inner = self.lock();
        let end = inner.pcm.len().min(start.saturating_add(limit));
        let samples = inner.pcm.get(start..end).unwrap_or_default().to_vec();
        (samples, inner.finished && end >= inner.pcm.len())
    }

    /// Calls `listener` for every change until the end. It must not use this
    /// recording itself.
    pub fn listen(&self, listener: impl Fn() + Send + 'static) {
        let mut inner = self.lock();
        listener();
        if !inner.finished {
            inner.listeners.push(Box::new(listener));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn it_can_be_read_while_it_grows() {
        let recording = Recording::new();
        let changes = Arc::new(AtomicU32::new(0));
        let counter = changes.clone();
        recording.listen(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        recording.push(&[1., 2., 3.]);
        assert_eq!(recording.read(1, 10), (vec![2., 3.], false));
        recording.push(&[4.]);
        assert_eq!(recording.read(0, 2), (vec![1., 2.], false));
        recording.finish();
        recording.push(&[5.]);
        recording.finish();
        assert_eq!(recording.read(2, 10), (vec![3., 4.], true));
        assert_eq!(recording.read(9, 10), (vec![], true));
        assert_eq!(changes.load(Ordering::Relaxed), 4);
    }
}
