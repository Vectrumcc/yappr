//! Trying one entry of the history again with a model that someone picked for
//! it. The usual model, the settings and the cursor have nothing to do with it.

use super::{Event, Hub, spawn};
use crate::{
    catalog::catalog,
    engine::CancelToken,
    history::{self, Attempted},
    keeper::Order,
    view::{Attempt, Trouble},
    vocab,
    worker::{Answer, Job, Problem},
};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(super) struct Attempts {
    under_way: HashMap<i64, UnderWay>,
    /// Counts them, so an answer that comes too late isn't taken for the one
    /// of the next attempt.
    made: u64,
}

struct UnderWay {
    number: u64,
    model: String,
    cancel: CancelToken,
}

impl Attempts {
    pub(super) fn is_empty(&self) -> bool {
        self.under_way.is_empty()
    }

    pub(super) fn cancel_all(&self) {
        self.under_way.values().for_each(|a| a.cancel.cancel());
    }

    /// The model, if this is still what everyone waits for.
    fn model(&self, entry: i64, number: u64) -> Option<String> {
        let attempt = self.under_way.get(&entry)?;
        (attempt.number == number).then(|| attempt.model.clone())
    }
}

impl Hub {
    pub(super) fn attempt(&mut self, entry: i64, model: String) {
        if self.view.is_trying(entry) {
            return;
        }
        if !self.view.installed.contains(&model) {
            self.attempt_failed(entry, model, Trouble::ModelGone);
            return;
        }
        self.attempts.made += 1;
        let number = self.attempts.made;
        let cancel = CancelToken::new();
        let under_way = UnderWay {
            number,
            model: model.clone(),
            cancel: cancel.clone(),
        };
        self.attempts.under_way.insert(entry, under_way);
        let working = Attempt::Working {
            model: model.clone(),
        };
        self.view.attempts.insert(entry, working);
        let (events, worker) = (self.events.clone(), self.worker.clone());
        let recordings = self.paths.recordings();
        let languages = self.view.settings.listen_for();
        spawn("try again", move || {
            let tell = move |answer| {
                let _ = events.send(Event::Attempted {
                    entry,
                    number,
                    answer,
                });
            };
            match history::read_recording(&recordings, entry) {
                Ok(pcm) => worker.attempt(
                    model,
                    Job {
                        pcm: Arc::new(pcm),
                        languages,
                        cancel,
                        answer: Box::new(move |answer| tell(Some(answer))),
                    },
                ),
                Err(e) => {
                    log::warn!("{e:#}");
                    tell(None);
                }
            }
        });
    }

    fn attempt_failed(&mut self, entry: i64, model: String, why: Trouble) {
        self.attempts.under_way.remove(&entry);
        self.view
            .attempts
            .insert(entry, Attempt::Failed { model, why });
    }

    /// The answer is `None` if there was nothing to transcribe any more.
    pub(super) fn attempt_answered(&mut self, entry: i64, number: u64, answer: Option<Answer>) {
        let Some(model) = self.attempts.model(entry, number) else {
            // Someone cancelled it.
            return;
        };
        let why = match answer {
            None => Trouble::NoRecording,
            Some(Ok(None)) => Trouble::Silent,
            Some(Ok(Some(text))) => {
                let text = vocab::apply(&self.view.settings.vocabulary, &text).text;
                let _ = self.keeper.send(Order::Attempt {
                    entry,
                    number,
                    model,
                    text,
                });
                return;
            }
            Some(Err(Problem::OutOfMemory)) => Trouble::OutOfMemory,
            // Its file may have been deleted by hand.
            Some(Err(_)) if !self.has_model(&model) => Trouble::ModelGone,
            Some(Err(_)) => Trouble::Failed,
        };
        self.attempt_failed(entry, model, why);
    }

    fn has_model(&self, id: &str) -> bool {
        catalog()
            .get(id)
            .is_some_and(|m| self.store.is_installed(m))
    }

    pub(super) fn attempt_saved(&mut self, entry: i64, number: u64, result: Option<Attempted>) {
        let Some(model) = self.attempts.model(entry, number) else {
            return;
        };
        match result {
            Some(Attempted::Written | Attempted::Gone) => self.end_attempt(entry),
            Some(Attempted::Same) => {
                self.end_attempt(entry);
                self.view.attempts.insert(entry, Attempt::Same { model });
            }
            None => self.attempt_failed(entry, model, Trouble::NotSaved),
        }
    }

    /// Cancels it, or forgets how it went.
    pub(super) fn end_attempt(&mut self, entry: i64) {
        if let Some(attempt) = self.attempts.under_way.remove(&entry) {
            attempt.cancel.cancel();
        }
        self.view.attempts.remove(&entry);
    }

    /// Nobody needs a text for an entry that was deleted.
    pub(super) fn look_for_attempts(&self) {
        if !self.view.attempts.is_empty() {
            let entries = self.view.attempts.keys().copied().collect();
            let _ = self.keeper.send(Order::AreThere(entries));
        }
    }

    pub(super) fn model_is_gone(&mut self, model: &str) {
        let mut with_it = Vec::new();
        for (entry, attempt) in &self.attempts.under_way {
            if attempt.model == model {
                attempt.cancel.cancel();
                with_it.push(*entry);
            }
        }
        for entry in with_it {
            self.attempt_failed(entry, model.to_owned(), Trouble::ModelGone);
        }
    }
}
