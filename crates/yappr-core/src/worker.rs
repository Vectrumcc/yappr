//! The one place on this computer where transcribing happens. Dictations made
//! here and those of paired computers wait in the same line.

use crate::engine::{CancelToken, EngineError, Processor};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

pub use yappr_link::request::{Answer, Problem, Request, Transcriber};

/// Turns speech into text. The real one is
/// [`LocalEngine`](crate::engine::LocalEngine).
pub trait Engine: Send {
    fn load(&mut self, model: &str) -> Result<(), EngineError>;
    /// `None` means nobody spoke.
    fn transcribe(
        &mut self,
        model: &str,
        pcm: &[f32],
        languages: &[String],
        cancel: &CancelToken,
    ) -> Result<Option<String>, EngineError>;
    fn unload(&mut self);
    /// Finds out how fast `model` is here, unless that is known.
    fn measure(&mut self, model: &str, cancel: &CancelToken) -> Result<(), EngineError>;
}

impl From<EngineError> for Problem {
    fn from(e: EngineError) -> Self {
        match e {
            EngineError::Cancelled => Self::Cancelled,
            EngineError::OutOfMemory => Self::OutOfMemory,
            EngineError::BadModel(_) | EngineError::Failed(_) => Self::Failed,
        }
    }
}

pub struct Job {
    pub pcm: Arc<Vec<f32>>,
    pub languages: Vec<String>,
    /// Part of an audio file. Every dictation goes first, even if this has
    /// already begun.
    pub can_wait: bool,
    pub cancel: CancelToken,
    pub answer: Box<dyn FnOnce(Answer) + Send>,
}

/// Seconds of speech handled per second, by model and processor.
#[derive(Clone, Default)]
pub struct Speeds(Arc<Mutex<SpeedTable>>);

type OnMeasured = Box<dyn Fn(&str, Processor, f64) + Send>;

#[derive(Default)]
struct SpeedTable {
    known: HashMap<(String, Processor), f64>,
    changed: Option<OnMeasured>,
}

impl Speeds {
    fn lock(&self) -> MutexGuard<'_, SpeedTable> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// What was measured earlier, and what to do with new measurements.
    pub fn new(known: HashMap<(String, Processor), f64>, changed: OnMeasured) -> Self {
        Self(Arc::new(Mutex::new(SpeedTable {
            known,
            changed: Some(changed),
        })))
    }
    pub fn get(&self, model: &str, processor: Processor) -> Option<f64> {
        self.lock()
            .known
            .get(&(model.to_owned(), processor))
            .copied()
    }
    pub fn set(&self, model: &str, processor: Processor, realtime: f64) {
        let mut table = self.lock();
        table.known.insert((model.to_owned(), processor), realtime);
        if let Some(changed) = &table.changed {
            changed(model, processor, realtime);
        }
    }
    /// The better processor's speed for each model.
    pub fn best(&self) -> HashMap<String, f64> {
        let mut best = HashMap::new();
        for ((model, _), speed) in &self.lock().known {
            let entry = best.entry(model.clone()).or_insert(*speed);
            *entry = speed.max(*entry);
        }
        best
    }
}

/// Waiting dictations, at most. More would mean minutes of delay.
pub const LONGEST_QUEUE: usize = 16;
/// Of these, places that only this computer's own dictations get.
const RESERVED: usize = 4;

#[derive(Default)]
struct State {
    jobs: VecDeque<Job>,
    /// Those that can wait.
    later: VecDeque<Job>,
    /// The model to use for everything.
    model: Option<String>,
    prepare: bool,
    measure: VecDeque<String>,
    unload: bool,
    /// How long the model stays in memory unused.
    idle: Duration,
    quit: bool,
    busy: bool,
    /// Running right now, if it can be put off.
    measuring: Option<CancelToken>,
    /// The same for a job that can wait.
    waiting: Option<CancelToken>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Clone)]
pub struct Worker(Arc<Shared>);

impl Worker {
    /// `idle` is how long the model stays in memory unused.
    pub fn start(engine: Box<dyn Engine>, model: Option<String>, idle: Duration) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                model,
                idle,
                ..Default::default()
            }),
            wake: Condvar::new(),
        });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("transcribe".into())
            .spawn(move || run(&worker, engine))
            .expect("a thread can be started");
        Self(shared)
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.0.lock());
        self.0.wake.notify_all();
    }

    /// Puts a dictation at the end of the line.
    pub fn submit(&self, job: Job) {
        self.queue(job, LONGEST_QUEUE);
    }

    /// The same for a paired computer.
    pub fn submit_for_others(&self, job: Job) {
        self.queue(job, LONGEST_QUEUE - RESERVED);
    }

    fn queue(&self, job: Job, most: usize) {
        let mut state = self.0.lock();
        // Files are never in the way of a dictation, not even in this line.
        let before = state.jobs.len() + if job.can_wait { state.later.len() } else { 0 };
        let problem = if state.model.is_none() {
            Problem::NoModel
        } else if before >= most {
            Problem::Busy
        } else {
            if let Some(measuring) = &state.measuring {
                measuring.cancel();
            }
            if job.can_wait {
                state.later.push_back(job);
            } else {
                if let Some(waiting) = &state.waiting {
                    waiting.cancel();
                }
                state.jobs.push_back(job);
            }
            drop(state);
            self.0.wake.notify_all();
            return;
        };
        drop(state);
        (job.answer)(Err(problem));
    }

    /// Loads the model, because a dictation is on its way.
    pub fn prepare(&self) {
        self.change(|s| {
            s.prepare = true;
            if let Some(measuring) = &s.measuring {
                measuring.cancel();
            }
        });
    }

    pub fn use_model(&self, model: Option<String>) {
        self.change(|s| {
            if s.model != model {
                s.model = model;
                s.unload = true;
            }
        });
    }

    /// From now on, an unused model stays in memory for this long.
    pub fn unload_after(&self, idle: Duration) {
        self.change(|s| s.idle = idle);
    }

    /// Measures `model` as soon as nobody is waiting for text.
    pub fn measure(&self, model: String) {
        self.change(|s| s.measure.push_back(model));
    }

    /// Frees the model's file and memory before it is deleted.
    pub fn release(&self) {
        self.change(|s| s.unload = true);
    }

    /// Whether anything is being transcribed or waits for it.
    pub fn is_busy(&self) -> bool {
        let state = self.0.lock();
        state.busy || !state.jobs.is_empty() || !state.later.is_empty()
    }

    pub fn quit(&self) {
        self.change(|s| s.quit = true);
    }
}

impl Transcriber for Worker {
    fn transcribe(&self, request: Request) {
        self.prepare();
        let worker = self.clone();
        request.recording.when_finished(move |pcm| {
            worker.submit(Job {
                pcm,
                languages: request.languages,
                can_wait: request.can_wait,
                cancel: request.cancel,
                answer: request.answer,
            });
        });
    }
}

enum Task {
    /// With a token of its own if it can be put off.
    Job(Job, String, Option<CancelToken>),
    Load(String),
    Measure(String, CancelToken),
    Unload,
    Quit,
}

fn next(shared: &Shared, loaded: bool) -> Task {
    let mut state = shared.lock();
    state.busy = false;
    state.measuring = None;
    state.waiting = None;
    let since = Instant::now();
    loop {
        if state.quit {
            return Task::Quit;
        }
        if std::mem::take(&mut state.unload) {
            return Task::Unload;
        }
        if let Some(model) = state.model.clone() {
            if let Some(job) = state.jobs.pop_front() {
                state.busy = true;
                state.prepare = false;
                return Task::Job(job, model, None);
            }
            if std::mem::take(&mut state.prepare) {
                return Task::Load(model);
            }
            if let Some(job) = state.later.pop_front() {
                state.busy = true;
                let put_off = CancelToken::new();
                state.waiting = Some(put_off.clone());
                return Task::Job(job, model, Some(put_off));
            }
        }
        if let Some(model) = state.measure.pop_front() {
            let cancel = CancelToken::new();
            state.measuring = Some(cancel.clone());
            return Task::Measure(model, cancel);
        }
        state = if loaded {
            let left = state.idle.saturating_sub(since.elapsed());
            if left.is_zero() {
                return Task::Unload;
            }
            shared
                .wake
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0
        } else {
            shared
                .wake
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner)
        };
    }
}

fn run(shared: &Shared, mut engine: Box<dyn Engine>) {
    let mut loaded = false;
    loop {
        match next(shared, loaded) {
            Task::Job(job, model, put_off) => {
                let cancel = match &put_off {
                    Some(put_off) => {
                        let stop = put_off.clone();
                        job.cancel.when_cancelled(move || stop.cancel());
                        put_off.clone()
                    }
                    None => job.cancel.clone(),
                };
                let answer = if job.cancel.is_cancelled() {
                    Err(Problem::Cancelled)
                } else {
                    engine
                        .transcribe(&model, &job.pcm, &job.languages, &cancel)
                        .map_err(|e| {
                            if !matches!(e, EngineError::Cancelled) {
                                log::error!("transcribing failed: {e}");
                            }
                            e.into()
                        })
                };
                loaded = true;
                let stopped = answer == Err(Problem::Cancelled);
                if stopped && put_off.is_some() && !job.cancel.is_cancelled() {
                    // Someone dictates. It gets another try right after that.
                    shared.lock().later.push_front(job);
                } else {
                    (job.answer)(answer);
                }
            }
            Task::Load(model) => match engine.load(&model) {
                Ok(()) => loaded = true,
                // The dictation itself will report it.
                Err(e) => log::warn!("{model} can't be loaded: {e}"),
            },
            Task::Measure(model, cancel) => {
                loaded = true;
                match engine.measure(&model, &cancel) {
                    // Someone started dictating. Later, then.
                    Err(EngineError::Cancelled) => shared.lock().measure.push_back(model),
                    Err(e) => log::warn!("{model} can't be measured: {e}"),
                    Ok(()) => {}
                }
            }
            Task::Unload => {
                engine.unload();
                loaded = false;
            }
            Task::Quit => return,
        }
    }
}

/// Engines that don't need a model, for tests of everything around them.
pub mod fake {
    use super::*;

    /// Answers with a fixed text, after a while.
    pub struct Fixed {
        pub text: String,
        pub takes: Duration,
        pub log: Arc<Mutex<Vec<String>>>,
    }

    impl Fixed {
        pub fn new(text: &str, takes: Duration) -> Self {
            Self {
                text: text.to_owned(),
                takes,
                log: Arc::default(),
            }
        }
        fn note(&self, what: String) {
            self.log
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(what);
        }
    }

    fn wait(takes: Duration, cancel: &CancelToken) -> Result<(), EngineError> {
        let started = Instant::now();
        while started.elapsed() < takes {
            if cancel.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(5).min(takes));
        }
        Ok(())
    }

    impl Engine for Fixed {
        fn load(&mut self, model: &str) -> Result<(), EngineError> {
            self.note(format!("load {model}"));
            Ok(())
        }
        fn transcribe(
            &mut self,
            model: &str,
            pcm: &[f32],
            _: &[String],
            cancel: &CancelToken,
        ) -> Result<Option<String>, EngineError> {
            self.note(format!("transcribe {model}"));
            wait(self.takes, cancel)?;
            if self.text == "fail" {
                return Err(EngineError::Failed("as asked".into()));
            }
            let silent = pcm.iter().all(|s| s.abs() < 0.001);
            Ok((!silent).then(|| self.text.clone()))
        }
        fn unload(&mut self) {
            self.note("unload".into());
        }
        fn measure(&mut self, model: &str, cancel: &CancelToken) -> Result<(), EngineError> {
            self.note(format!("measure {model}"));
            wait(self.takes, cancel)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    type Log = Arc<Mutex<Vec<String>>>;

    fn start(text: &str, takes: u64, model: Option<&str>, idle: u64) -> (Worker, Log) {
        let engine = fake::Fixed::new(text, Duration::from_millis(takes));
        let log = engine.log.clone();
        let idle = Duration::from_millis(idle);
        (
            Worker::start(Box::new(engine), model.map(str::to_owned), idle),
            log,
        )
    }

    fn job(tx: &mpsc::Sender<(u32, Answer)>, n: u32) -> (Job, CancelToken) {
        let (tx, cancel) = (tx.clone(), CancelToken::new());
        let job = Job {
            pcm: Arc::new(vec![0.1; 1600]),
            languages: vec!["en".into()],
            can_wait: false,
            cancel: cancel.clone(),
            answer: Box::new(move |a| tx.send((n, a)).unwrap()),
        };
        (job, cancel)
    }

    fn wait_for(log: &Log, line: &str) {
        let started = Instant::now();
        while !log.lock().unwrap().iter().any(|l| l == line) {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "{line}: {log:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn dictations_are_answered_in_order() {
        let (worker, _) = start("hi", 5, Some("m"), 60_000);
        let (tx, rx) = mpsc::channel();
        for n in 0..5 {
            worker.submit(job(&tx, n).0);
        }
        assert!(worker.is_busy());
        let answers: Vec<_> = rx.iter().take(5).collect();
        assert_eq!(
            answers,
            (0..5)
                .map(|n| (n, Ok(Some("hi".into()))))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_cancelled_one_does_not_hold_up_the_rest() {
        let (worker, log) = start("hi", 5_000, Some("m"), 60_000);
        let (tx, rx) = mpsc::channel();
        let (first, cancel_first) = job(&tx, 0);
        let (second, cancel_second) = job(&tx, 1);
        worker.submit(first);
        worker.submit(second);
        wait_for(&log, "transcribe m");
        cancel_second.cancel();
        cancel_first.cancel();
        assert_eq!(rx.recv().unwrap(), (0, Err(Problem::Cancelled)));
        assert_eq!(rx.recv().unwrap(), (1, Err(Problem::Cancelled)));
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[test]
    fn without_a_model_or_with_a_full_queue_it_answers_at_once() {
        let (tx, rx) = mpsc::channel();
        start("hi", 0, None, 1).0.submit(job(&tx, 0).0);
        assert_eq!(rx.recv().unwrap().1, Err(Problem::NoModel));
        let (worker, log) = start("hi", 5_000, Some("m"), 60_000);
        worker.submit(job(&tx, 0).0);
        wait_for(&log, "transcribe m");
        for n in 0..=LONGEST_QUEUE as u32 {
            worker.submit(job(&tx, n).0);
        }
        assert_eq!(
            rx.recv().unwrap(),
            (LONGEST_QUEUE as u32, Err(Problem::Busy))
        );
    }

    #[test]
    fn an_unused_model_is_unloaded_and_a_new_choice_replaces_it() {
        let (worker, log) = start("hi", 0, Some("m"), 50);
        worker.prepare();
        wait_for(&log, "unload");
        worker.use_model(Some("n".into()));
        worker.prepare();
        wait_for(&log, "load n");
    }

    #[test]
    fn a_shorter_time_in_memory_counts_at_once() {
        let (worker, log) = start("hi", 0, Some("m"), 60_000);
        worker.prepare();
        wait_for(&log, "load m");
        worker.unload_after(Duration::from_millis(20));
        wait_for(&log, "unload");
    }

    #[test]
    fn a_dictation_goes_before_a_file_that_has_already_begun() {
        let (worker, log) = start("hi", 300, Some("m"), 60_000);
        let (tx, rx) = mpsc::channel();
        for n in [1, 2] {
            let (piece, _) = job(&tx, n);
            worker.submit(Job {
                can_wait: true,
                ..piece
            });
        }
        wait_for(&log, "transcribe m");
        worker.submit(job(&tx, 3).0);
        let answers: Vec<_> = rx.iter().take(3).collect();
        let hi = Ok(Some("hi".to_owned()));
        assert_eq!(answers, [(3, hi.clone()), (1, hi.clone()), (2, hi)]);
        // The first piece began twice.
        assert_eq!(log.lock().unwrap().len(), 4);
    }

    #[test]
    fn a_cancelled_file_is_not_begun_again() {
        let (worker, log) = start("hi", 5_000, Some("m"), 60_000);
        let (tx, rx) = mpsc::channel();
        let (piece, cancel) = job(&tx, 1);
        worker.submit(Job {
            can_wait: true,
            ..piece
        });
        wait_for(&log, "transcribe m");
        cancel.cancel();
        assert_eq!(rx.recv().unwrap(), (1, Err(Problem::Cancelled)));
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[test]
    fn measuring_waits_for_dictations() {
        let (worker, log) = start("hi", 300, Some("m"), 60_000);
        let (tx, rx) = mpsc::channel();
        worker.measure("m".into());
        wait_for(&log, "measure m");
        let started = Instant::now();
        worker.submit(job(&tx, 1).0);
        assert_eq!(rx.recv().unwrap().1, Ok(Some("hi".into())));
        assert!(started.elapsed() < Duration::from_millis(550));
        std::thread::sleep(Duration::from_millis(100));
        let log = log.lock().unwrap();
        assert_eq!(*log, ["measure m", "transcribe m", "measure m"]);
    }
}
