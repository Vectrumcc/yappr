//! Transcribing one recording with another model than the usual one.
//!
//! Dictations must not notice it. An attempt only begins when nobody speaks or
//! waits for text, it stops as soon as someone does, and starts over later.
//! There are never two models in memory, so the usual one leaves for a while.
//! If it was there before, it comes back as soon as the last attempt is over,
//! and not only when the next dictation needs it.

use super::{Answer, Engine, EngineError, Job, Problem, Shared, Speech, State, Worker, guarded};
use crate::engine::CancelToken;
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

/// A paired computer says when someone starts to speak, but not when they
/// change their mind. After this long nobody waits for them any more.
const SPEAKING: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Attempts {
    waiting: VecDeque<(String, Job)>,
    /// An attempt took the usual model's place in memory. Whether it was there
    /// before, and so has to come back.
    displaced: Option<bool>,
    /// People speaking on this computer right now.
    speaking: usize,
    /// Until when someone may be speaking on a paired one.
    speaking_there: Option<Instant>,
}

impl Attempts {
    pub(super) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The usual model is about to be loaded or used.
    pub(super) fn usual_is_back(&mut self) {
        self.displaced = None;
    }

    pub(super) fn someone_speaks_there(&mut self) {
        self.speaking_there = Some(Instant::now() + SPEAKING);
    }

    pub(super) fn nobody_speaks_there(&mut self) {
        self.speaking_there = None;
    }

    /// How long until one may begin, if one waits only for time to pass.
    pub(super) fn pause(&self) -> Option<Duration> {
        let until = self
            .speaking_there
            .filter(|_| self.speaking == 0 && !self.waiting.is_empty())?;
        Some(until.saturating_duration_since(Instant::now()))
    }

    fn may_begin(&self) -> bool {
        self.speaking == 0 && self.speaking_there.is_none_or(|t| t <= Instant::now())
    }
}

/// One attempt, for the engine.
pub(super) struct Attempt {
    model: String,
    speech: Speech,
    /// Also stops it when someone starts dictating.
    stop: CancelToken,
    /// Its model isn't the usual one.
    displaces: bool,
}

/// What to do about attempts once nobody waits for text.
pub(super) enum Then {
    Begin(Attempt),
    /// The last one is over, and the usual model was in memory before.
    BringBack(String),
    PutAway,
}

impl State {
    pub(super) fn next_attempt(&mut self, loaded: bool) -> Option<Then> {
        if self.attempts.may_begin()
            && let Some((model, job)) = self.attempts.waiting.pop_front()
        {
            let displaces = self.model.as_ref() != Some(&model);
            if displaces {
                // After several in a row, only the first knows.
                self.attempts.displaced.get_or_insert(loaded);
            } else {
                self.attempts.usual_is_back();
            }
            let stop = CancelToken::new();
            let stopped = stop.clone();
            job.cancel.when_cancelled(move || stopped.cancel());
            self.measuring = Some(stop.clone());
            let length = Duration::from_secs_f64(crate::audio::seconds(job.pcm.len()));
            self.begin(length, Some((job.answer, job.cancel.clone())));
            return Some(Then::Begin(Attempt {
                model,
                speech: Speech {
                    pcm: job.pcm,
                    languages: job.languages,
                    cancel: job.cancel,
                },
                stop,
                displaces,
            }));
        }
        let come_back = self.attempts.displaced.take()?;
        Some(match self.model.clone() {
            Some(model) if come_back => Then::BringBack(model),
            _ => Then::PutAway,
        })
    }
}

impl Attempt {
    fn transcribe(&self, engine: &mut Box<dyn Engine>) -> Answer {
        let Speech {
            pcm,
            languages,
            cancel,
        } = &self.speech;
        if cancel.is_cancelled() {
            return Err(Problem::Cancelled);
        }
        let answer = guarded(engine, |e| {
            if self.displaces {
                e.make_room(&self.model)?;
            }
            e.transcribe(&self.model, pcm, languages, &self.stop)
        });
        answer.map_err(|e| {
            if !matches!(e, EngineError::Cancelled) {
                log::error!("trying again with {} failed: {e}", self.model);
            }
            e.into()
        })
    }

    /// Does it and answers, or puts it back in line. Returns `false` if the
    /// engine was given up meanwhile.
    pub(super) fn run(self, shared: &Shared, engine: &mut Box<dyn Engine>, number: usize) -> bool {
        let answer = self.transcribe(engine);
        let mut state = shared.lock();
        if state.stuck != number {
            return false;
        }
        let waiting = state.running.as_mut().and_then(|r| r.waiting.take());
        let Some((tell, cancel)) = waiting else {
            return true;
        };
        if answer.is_err() && self.stop.is_cancelled() && !cancel.is_cancelled() {
            // Someone started dictating. Later, then, from the beginning.
            let job = Job {
                pcm: self.speech.pcm,
                languages: self.speech.languages,
                cancel,
                answer: tell,
            };
            state.attempts.waiting.push_front((self.model, job));
        } else {
            drop(state);
            tell(answer);
        }
        true
    }
}

/// Someone is speaking into this computer for as long as this exists.
pub(super) struct Speaking(Arc<Shared>);

impl Drop for Speaking {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.attempts.speaking = state.attempts.speaking.saturating_sub(1);
        drop(state);
        self.0.wake.notify_all();
    }
}

impl Worker {
    /// Transcribes with `model` instead of the usual one, as soon as nobody
    /// dictates or waits for text.
    pub fn attempt(&self, model: String, job: Job) {
        self.change(|s| s.attempts.waiting.push_back((model, job)));
    }

    pub(super) fn someone_speaks(&self) -> Speaking {
        self.change(|s| {
            s.attempts.speaking += 1;
            s.get_ready();
        });
        Speaking(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        recording::Recording,
        worker::{Request, Transcriber},
    };
    use std::sync::{
        Mutex,
        mpsc::{Receiver, Sender, channel},
    };

    type Log = Arc<Mutex<Vec<String>>>;

    /// Hears the name of its model. "slow" takes half a minute, "stuck" never
    /// ends and "large" doesn't fit into memory.
    #[derive(Clone)]
    struct Names(Log);

    impl Names {
        fn note(&self, what: String) {
            self.0.lock().unwrap().push(what);
        }
    }

    impl Engine for Names {
        fn load(&mut self, model: &str) -> Result<(), EngineError> {
            self.note(format!("load {model}"));
            Ok(())
        }
        fn make_room(&mut self, model: &str) -> Result<(), EngineError> {
            self.note(format!("room for {model}"));
            match model {
                "large" => Err(EngineError::OutOfMemory),
                _ => Ok(()),
            }
        }
        fn transcribe(
            &mut self,
            model: &str,
            _: &[f32],
            _: &[String],
            cancel: &CancelToken,
        ) -> Result<Option<String>, EngineError> {
            self.note(model.to_owned());
            assert_ne!(model, "crash");
            let started = Instant::now();
            while model == "stuck" || model == "slow" && started.elapsed() < Duration::from_secs(30)
            {
                if model == "slow" && cancel.is_cancelled() {
                    return Err(EngineError::Cancelled);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(Some(model.to_owned()))
        }
        fn unload(&mut self) {
            self.note("unload".into());
        }
        fn measure(&mut self, model: &str, _: &CancelToken) -> Result<(), EngineError> {
            self.note(format!("measure {model}"));
            Ok(())
        }
    }

    struct Desk {
        worker: Worker,
        log: Log,
        tx: Sender<(u32, Answer)>,
        rx: Receiver<(u32, Answer)>,
    }

    const SOON: Duration = Duration::from_secs(10);

    impl Desk {
        fn new(model: Option<&str>) -> Self {
            let log = Log::default();
            let engine = Names(log.clone());
            let engines = super::super::fake::always(engine);
            let (tx, rx) = channel();
            Self {
                worker: Worker::start(engines, model.map(str::to_owned), SOON * 6),
                log,
                tx,
                rx,
            }
        }

        fn job(&self, n: u32) -> (Job, CancelToken) {
            let (tx, cancel) = (self.tx.clone(), CancelToken::new());
            let job = Job {
                pcm: Arc::new(vec![0.1; 1600]),
                languages: vec!["en".into()],
                cancel: cancel.clone(),
                answer: Box::new(move |a| tx.send((n, a)).unwrap()),
            };
            (job, cancel)
        }

        fn attempt(&self, n: u32, model: &str) -> CancelToken {
            let (job, cancel) = self.job(n);
            self.worker.attempt(model.into(), job);
            cancel
        }

        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }

        #[track_caller]
        fn until(&self, what: &str, check: impl Fn(&[String]) -> bool) {
            let started = Instant::now();
            while !check(&self.log()) {
                assert!(started.elapsed() < SOON, "{what}: {:?}", self.log());
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        #[track_caller]
        fn until_last(&self, line: &str) {
            self.until(line, |log| log.last().is_some_and(|l| l == line));
        }

        #[track_caller]
        fn answer(&self) -> (u32, Answer) {
            self.rx.recv_timeout(SOON).unwrap()
        }

        /// Lets the usual model into memory.
        fn warm_up(&self) {
            self.worker.prepare();
            self.until_last("load usual");
            self.worker.change(|s| s.attempts.nobody_speaks_there());
        }
    }

    fn said(model: &str) -> Answer {
        Ok(Some(model.into()))
    }

    #[test]
    fn the_usual_model_is_back_before_anyone_needs_it() {
        let desk = Desk::new(Some("usual"));
        desk.warm_up();
        desk.attempt(1, "other");
        desk.attempt(2, "third");
        assert_eq!(desk.answer(), (1, said("other")));
        assert_eq!(desk.answer(), (2, said("third")));
        let all = [
            "load usual",
            "room for other",
            "other",
            "room for third",
            "third",
            "load usual",
        ];
        desk.until("the usual one", |log| log.len() >= all.len());
        assert_eq!(desk.log(), all);
        desk.worker.submit(desk.job(3).0);
        assert_eq!(desk.answer(), (3, said("usual")));
    }

    #[test]
    fn what_wasnt_in_memory_before_isnt_afterwards() {
        for usual in [Some("usual"), None] {
            let desk = Desk::new(usual);
            desk.attempt(1, "other");
            assert_eq!(desk.answer(), (1, said("other")));
            desk.until_last("unload");
        }
    }

    #[test]
    fn the_usual_model_needs_no_moving() {
        let desk = Desk::new(Some("usual"));
        desk.warm_up();
        desk.attempt(1, "usual");
        assert_eq!(desk.answer(), (1, said("usual")));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(desk.log(), ["load usual", "usual"]);
    }

    #[test]
    fn a_dictation_goes_first_and_the_attempt_starts_over() {
        let desk = Desk::new(Some("usual"));
        let cancel = desk.attempt(1, "slow");
        desk.until_last("slow");
        assert!(desk.worker.is_busy());
        let started = Instant::now();
        desk.worker.submit(desk.job(2).0);
        assert_eq!(desk.answer(), (2, said("usual")));
        assert!(started.elapsed() < Duration::from_secs(5));
        desk.until("a second start", |log| {
            log.iter().filter(|l| *l == "slow").count() == 2
        });
        cancel.cancel();
        assert_eq!(desk.answer(), (1, Err(Problem::Cancelled)));
        // The dictation left it in memory.
        desk.until_last("load usual");
    }

    #[test]
    fn it_waits_for_as_long_as_someone_speaks() {
        let desk = Desk::new(Some("usual"));
        let cancel = desk.attempt(1, "slow");
        desk.until_last("slow");
        let recording = Recording::new();
        let tx = desk.tx.clone();
        desk.worker.transcribe(Request {
            recording: recording.clone(),
            languages: Vec::new(),
            cancel: CancelToken::new(),
            answer: Box::new(move |a| tx.send((2, a)).unwrap()),
        });
        // Its model is there before the words are.
        desk.until_last("load usual");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(desk.log().last().unwrap(), "load usual");
        recording.push(&[0.1; 1600]);
        recording.finish();
        assert_eq!(desk.answer(), (2, said("usual")));
        desk.until_last("slow");
        cancel.cancel();
        assert_eq!(desk.answer(), (1, Err(Problem::Cancelled)));
    }

    #[test]
    fn it_waits_for_a_paired_computer_but_not_forever() {
        let desk = Desk::new(Some("usual"));
        desk.worker.prepare();
        desk.until_last("load usual");
        desk.attempt(1, "other");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(desk.log(), ["load usual"]);
        desk.worker.submit_for_others(desk.job(2).0);
        assert_eq!(desk.answer(), (2, said("usual")));
        assert_eq!(desk.answer(), (1, said("other")));
        // The next one changes their mind.
        desk.worker.prepare();
        desk.attempt(3, "other");
        desk.worker.change(|s| {
            s.attempts.speaking_there = Some(Instant::now() + Duration::from_millis(50));
        });
        assert_eq!(desk.answer(), (3, said("other")));
    }

    #[test]
    fn whatever_goes_wrong_the_usual_model_comes_back() {
        let desk = Desk::new(Some("usual"));
        desk.warm_up();
        desk.attempt(1, "large");
        assert_eq!(desk.answer(), (1, Err(Problem::OutOfMemory)));
        desk.until_last("load usual");
        // A crash as well.
        desk.attempt(2, "crash");
        assert_eq!(desk.answer(), (2, Err(Problem::Failed)));
        desk.until_last("load usual");
        // Or an engine that never comes back.
        desk.worker.change(|s| s.patience = Duration::ZERO);
        desk.attempt(3, "stuck");
        assert_eq!(desk.answer(), (3, Err(Problem::Failed)));
        desk.until_last("load usual");
        desk.worker.submit(desk.job(4).0);
        assert_eq!(desk.answer(), (4, said("usual")));
    }

    #[test]
    fn a_cancelled_one_never_begins() {
        let desk = Desk::new(Some("usual"));
        let first = desk.attempt(1, "slow");
        desk.until_last("slow");
        desk.attempt(2, "other").cancel();
        first.cancel();
        assert_eq!(desk.answer(), (1, Err(Problem::Cancelled)));
        assert_eq!(desk.answer(), (2, Err(Problem::Cancelled)));
        assert!(!desk.log().iter().any(|l| l.contains("other")));
    }

    #[test]
    fn choosing_or_deleting_a_model_meanwhile_leaves_the_right_one() {
        let desk = Desk::new(Some("usual"));
        desk.warm_up();
        let cancel = desk.attempt(1, "slow");
        desk.until_last("slow");
        desk.worker.use_model(Some("new".into()));
        cancel.cancel();
        assert_eq!(desk.answer(), (1, Err(Problem::Cancelled)));
        desk.until_last("load new");
        desk.worker.submit(desk.job(2).0);
        assert_eq!(desk.answer(), (2, said("new")));
    }
}
