//! Clean-up, as far as the hub is concerned: which texts get it, and getting
//! its model.
//!
//! Every text that this computer inserts or keeps comes through
//! [`Hub::clean_up`] once and goes on in [`Hub::send_on`], with or without the
//! model's help.

use super::{Event, Hub, Put, lock, spawn};
use crate::{
    clean_up::{Cleaned, Cleaner, Kept, Model, Request, SIZE, Trouble, time_for},
    dictation::{Id, Input},
    download::{DownloadError, Stop},
    engine::CancelToken,
    insert::Way,
    net::{
        protocol::{Download, DownloadProblem},
        server::InsertAnswer,
    },
    settings::Settings,
    vocab,
};
use std::{
    io,
    path::Path,
    time::{Duration, Instant},
};

/// Nobody waits longer than this for a text, whatever happens.
const PATIENCE: Duration = Duration::from_secs(30);
/// A phone gives up after 45 seconds, and typing takes some of them.
const PHONES_PATIENCE: Duration = Duration::from_secs(15);
/// The thread keeps to the time. This much later the hub goes on without it.
const GRACE: Duration = Duration::from_secs(2);
/// After two failures in a row nobody has to wait for a third one for a while.
const FAILURES: u32 = 2;
const REST: Duration = Duration::from_secs(600);

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shown {
    pub installed: bool,
    pub download: Option<Download>,
    /// Why texts are used as they were spoken at the moment.
    pub trouble: Option<Trouble>,
}

/// What the window asks for.
pub enum Get {
    Model,
    /// Stops the download.
    Nothing,
    /// Deletes the model.
    RidOfIt,
}

/// What other threads report.
pub(super) enum News {
    Progress(u64),
    Downloaded(Result<(), DownloadError>),
    Cleaned(u64, Cleaned),
}

/// Where a text goes.
pub(super) enum For {
    /// To the cursor.
    Dictation(Id),
    /// Into the history, after trying again.
    Entry(i64),
    /// To the cursor, from a phone.
    Phone(InsertAnswer),
}

struct Waiting {
    number: u64,
    goes: For,
    said: String,
    until: Instant,
}

pub(super) struct CleanUp {
    cleaner: Cleaner,
    kept: Kept,
    waiting: Vec<Waiting>,
    next: u64,
    /// Stops the download.
    stop: Option<Stop>,
    failures: u32,
    rests_until: Option<Instant>,
}

impl CleanUp {
    pub fn start(
        model: Box<dyn Model>,
        folder: &Path,
        host: &str,
        idle: Duration,
    ) -> io::Result<Self> {
        Ok(Self {
            cleaner: Cleaner::start(model, idle)?,
            kept: Kept::new(folder, host),
            waiting: Vec::new(),
            next: 0,
            stop: None,
            failures: 0,
            rests_until: None,
        })
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.waiting.iter().map(|w| w.until).min()
    }

    fn is_resting(&self) -> bool {
        self.rests_until.is_some_and(|t| Instant::now() < t)
    }
}

impl Hub {
    fn cleans_up(&self) -> bool {
        self.view.settings.dictation.clean_up
            && self.view.clean_up.installed
            && !self.clean_up.is_resting()
    }

    /// Someone speaks, so a text will come soon.
    pub(super) fn prepare_clean_up(&self) {
        if self.cleans_up() {
            self.clean_up.cleaner.prepare(self.clean_up.kept.path());
        }
    }

    /// Has a text cleaned up if the user wants that. Nothing waits for it here.
    pub(super) fn clean_up(&mut self, goes: For, said: String, cancel: &CancelToken) {
        let from_phone = |goes: &For| matches!(goes, For::Phone(_));
        // Without clean-up it could overtake an earlier one from a phone.
        let in_line =
            from_phone(&goes) && self.clean_up.waiting.iter().any(|w| from_phone(&w.goes));
        if !self.cleans_up() && !in_line {
            return self.send_on(goes, &said, None);
        }
        let cancel = cancel.clone();
        if !self.cleans_up() {
            // It only waits for its turn.
            cancel.cancel();
        }
        let most = if from_phone(&goes) {
            PHONES_PATIENCE
        } else {
            PATIENCE
        };
        // Those before it are cleaned up first.
        let before: Duration = self
            .clean_up
            .waiting
            .iter()
            .map(|w| time_for(&w.said))
            .sum();
        let patience = most.min(before + time_for(&said));
        self.clean_up.next += 1;
        let number = self.clean_up.next;
        let until = Instant::now() + patience;
        let events = self.events.clone();
        let works = self.clean_up.cleaner.clean(Request {
            model: self.clean_up.kept.path().to_owned(),
            said: said.clone(),
            cancel,
            until,
            answer: Box::new(move |cleaned| {
                let _ = events.send(Event::CleanUp(News::Cleaned(number, cleaned)));
            }),
        });
        if works {
            self.clean_up.waiting.push(Waiting {
                number,
                goes,
                said,
                until: until + GRACE,
            });
        } else {
            self.send_on(goes, &said, None);
        }
    }

    /// The text is ready: corrects its words and sends it on its way.
    fn send_on(&mut self, goes: For, said: &str, cleaned: Option<String>) {
        let words = &self.view.settings.vocabulary;
        let text = vocab::apply(words, cleaned.as_deref().unwrap_or(said)).text;
        // What it would be without clean-up.
        let original = cleaned.map(|_| vocab::apply(words, said).text);
        let original = original.filter(|o| *o != text);
        match goes {
            For::Dictation(id) => {
                // It may have been cancelled meanwhile.
                if let Some(job) = self.jobs.get_mut(&id) {
                    job.original = original;
                    let text = Some(text);
                    self.input(Input::Transcribed { id, text });
                }
            }
            For::Entry(entry) => self.tried_again(entry, &text, original.as_deref()),
            For::Phone(answer) => {
                self.last_use = Instant::now();
                let way = Way::from(&self.view.settings.dictation);
                let _ = self.inserter.send(Put::FromPhone { text, way, answer });
            }
        }
    }

    pub(super) fn clean_up_news(&mut self, news: News) {
        match news {
            News::Progress(have) => {
                if let Some(download) = &mut self.view.clean_up.download {
                    download.have = have;
                }
            }
            News::Downloaded(result) => self.clean_up_downloaded(result),
            News::Cleaned(number, cleaned) => {
                // The first answer counts, and the hub may have gone on.
                let waiting = &mut self.clean_up.waiting;
                let Some(at) = waiting.iter().position(|w| w.number == number) else {
                    return;
                };
                let w = waiting.remove(at);
                match cleaned.trouble {
                    Some(trouble) => self.count_trouble(trouble),
                    // Without a new text it may not even have been asked.
                    None if cleaned.text.is_some() => self.give_clean_up_a_chance(),
                    None => {}
                }
                self.send_on(w.goes, &w.said, cleaned.text);
            }
        }
    }

    fn count_trouble(&mut self, trouble: Trouble) {
        self.clean_up.failures += 1;
        if self.clean_up.failures >= FAILURES {
            log::warn!("clean-up is off for a while: {trouble}");
            self.clean_up.rests_until = Some(Instant::now() + REST);
            self.clean_up.cleaner.release();
            self.view.clean_up.trouble = Some(trouble);
        }
    }

    /// Goes on without the model where it should have answered by now.
    pub(super) fn look_at_clean_up(&mut self) {
        let now = Instant::now();
        while let Some(at) = self.clean_up.waiting.iter().position(|w| w.until <= now) {
            let w = self.clean_up.waiting.remove(at);
            self.count_trouble(Trouble::Slow);
            self.send_on(w.goes, &w.said, None);
        }
    }

    /// The app ends. A text that still waits goes into the history, or at
    /// least its recording does.
    pub(super) fn keep_waiting_texts(&mut self) {
        for w in std::mem::take(&mut self.clean_up.waiting) {
            let For::Dictation(id) = w.goes else {
                continue;
            };
            let Some(job) = self.jobs.get(&id) else {
                continue;
            };
            if self.view.settings.dictation.keep_history {
                let text = vocab::apply(&self.view.settings.vocabulary, &w.said).text;
                self.remember(job, &text);
            } else if job.entry.is_none() {
                let pcm = job.recording.pcm();
                let problem = "Yappr was closed too early";
                if let Err(e) = lock(&self.history).add_failed(job.started, &pcm, problem) {
                    log::error!("the recording can't be saved: {e:#}");
                }
            }
        }
    }

    pub(super) fn clean_up_changed(&mut self, before: &Settings, after: &Settings) {
        let (before, after) = (&before.dictation, &after.dictation);
        if before.clean_up != after.clean_up {
            // Switching it off and on again gives it another chance.
            self.give_clean_up_a_chance();
            if !after.clean_up {
                self.clean_up.cleaner.release();
            }
        }
        if before.unload_model_after_seconds != after.unload_model_after_seconds {
            let idle = super::unload_after(&self.view.settings);
            self.clean_up.cleaner.release_after(idle);
        }
    }

    fn give_clean_up_a_chance(&mut self) {
        self.clean_up.failures = 0;
        self.clean_up.rests_until = None;
        self.view.clean_up.trouble = None;
    }

    // --- Its model ---

    pub(super) fn find_clean_up_model(&mut self) {
        self.view.clean_up.installed = self.clean_up.kept.is_installed();
    }

    pub(super) fn get_clean_up(&mut self, what: Get) {
        match what {
            Get::Model => self.download_clean_up_model(),
            Get::Nothing => {
                self.view.clean_up.download = None;
                if let Some(stop) = &self.clean_up.stop {
                    stop.stop();
                }
            }
            Get::RidOfIt => {
                self.clean_up.cleaner.release();
                if let Err(e) = self.clean_up.kept.delete() {
                    log::warn!("the clean-up model can't be deleted: {e}");
                }
                self.give_clean_up_a_chance();
                self.find_clean_up_model();
                self.list_models();
            }
        }
    }

    fn download_clean_up_model(&mut self) {
        // One that is just being stopped has to end first.
        if self.clean_up.stop.is_some() || self.view.clean_up.installed {
            return;
        }
        self.view.clean_up.download = Some(Download {
            model: String::new(),
            have: 0,
            size: SIZE,
            problem: None,
        });
        let stop = Stop::default();
        self.clean_up.stop = Some(stop.clone());
        let (events, kept, agent) = (
            self.events.clone(),
            self.clean_up.kept.clone(),
            self.agent.clone(),
        );
        spawn("clean-up download", move || {
            let mut told = Instant::now();
            let mut progress = |have| {
                if told.elapsed() > Duration::from_millis(250) {
                    told = Instant::now();
                    let _ = events.send(Event::CleanUp(News::Progress(have)));
                }
            };
            let result = kept.download(&agent, &stop, &mut progress);
            let _ = events.send(Event::CleanUp(News::Downloaded(result)));
        });
    }

    fn clean_up_downloaded(&mut self, result: Result<(), DownloadError>) {
        self.clean_up.stop = None;
        self.find_clean_up_model();
        let problem = match result {
            Ok(()) => {
                self.give_clean_up_a_chance();
                self.view.clean_up.download = None;
                self.list_models();
                return;
            }
            Err(DownloadError::Cancelled) => {
                self.view.clean_up.download = None;
                return;
            }
            Err(DownloadError::DiskFull) => DownloadProblem::DiskFull,
            Err(e) => {
                log::warn!("downloading the clean-up model failed: {e}");
                if matches!(e, DownloadError::Connection(_)) {
                    DownloadProblem::Connection
                } else {
                    DownloadProblem::Failed
                }
            }
        };
        if let Some(download) = &mut self.view.clean_up.download {
            download.problem = Some(problem);
        }
    }
}
