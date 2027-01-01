//! Audio files dropped onto the window. One at a time, piece by piece, and
//! dictations go first. The text only goes to the window: it's usually what
//! someone else said, so it's neither typed nor kept.

use super::{Event, Hub, capital, spawn};
use crate::{
    audio_file::{self, Contents, LONGEST, Unusable},
    engine::{CancelToken, segments},
    recording::Recording,
    view::{File, FileStage, explain},
    vocab,
    worker::{Answer, Problem, Request},
};
use std::{path::PathBuf, sync::Arc, time::Instant};

/// The file the window shows.
pub(super) struct Opened {
    /// Tells late answers for an earlier file apart.
    id: u64,
    cancel: CancelToken,
    /// `None` until it's read.
    contents: Option<Contents>,
    /// What was said in the pieces that are done.
    texts: Vec<String>,
    /// The next piece to transcribe.
    next: usize,
    /// Someone is on it.
    asked: bool,
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Hub {
    pub(super) fn open_file(&mut self, path: PathBuf) {
        if self.view.file.as_ref().is_some_and(File::is_busy) {
            return;
        }
        self.files += 1;
        let (id, cancel) = (self.files, CancelToken::new());
        let name = path.file_name().unwrap_or(path.as_os_str());
        self.view.file = Some(File {
            id,
            name: name.to_string_lossy().into_owned(),
            stage: FileStage::Reading,
        });
        self.opened = Some(Opened {
            id,
            cancel: cancel.clone(),
            contents: None,
            texts: Vec::new(),
            next: 0,
            asked: false,
        });
        let events = self.events.clone();
        spawn("read a file", move || {
            let result = audio_file::read(&path, Some(LONGEST), &cancel);
            let _ = events.send(Event::FileRead { id, result });
        });
    }

    /// Stops it if it isn't done, and forgets the text if it is.
    pub(super) fn close_file(&mut self) {
        self.opened = None;
        self.view.file = None;
    }

    pub(super) fn file_read(&mut self, id: u64, result: Result<Contents, Unusable>) {
        let Some(opened) = self.opened.as_mut().filter(|o| o.id == id) else {
            return;
        };
        match result {
            Ok(contents) => {
                opened.contents = Some(contents);
                self.show_file(FileStage::Transcribing { percent: 0 });
            }
            Err(e) => self.file_useless(e),
        }
    }

    /// Hands over the next piece, as soon as nobody dictates.
    pub(super) fn go_on_with_file(&mut self) {
        let working = matches!(
            self.view.file,
            Some(File {
                stage: FileStage::Transcribing { .. },
                ..
            })
        );
        if !working || !self.jobs.is_empty() || !self.view.retrying.is_empty() {
            return;
        }
        let local = self.view.chosen().is_none() || self.view.is_stepping_in();
        self.ask_for_piece(local);
    }

    fn ask_for_piece(&mut self, local: bool) {
        let Some(opened) = self.opened.as_mut().filter(|o| !o.asked) else {
            return;
        };
        let Some(contents) = &opened.contents else {
            return;
        };
        let Some(pcm) = contents.piece(opened.next) else {
            let damaged = contents.damaged;
            return self.file_done(damaged);
        };
        opened.asked = true;
        let (id, cancel) = (opened.id, opened.cancel.clone());
        let events = self.events.clone();
        self.transcriber(local).transcribe(Request {
            recording: Recording::complete(pcm),
            languages: self.view.settings.listen_for(),
            can_wait: true,
            cancel,
            answer: Box::new(move |answer| {
                let _ = events.send(Event::FileAnswered { id, local, answer });
            }),
        });
    }

    pub(super) fn file_answered(&mut self, id: u64, local: bool, answer: Answer) {
        let can_step_in = self.can_step_in();
        let Some(opened) = self.opened.as_mut().filter(|o| o.id == id) else {
            return;
        };
        opened.asked = false;
        match answer {
            Ok(text) => {
                let text = text.map(|t| vocab::apply(&self.view.settings.vocabulary, &t).text);
                opened.texts.extend(text);
                opened.next += 1;
                let contents = opened.contents.as_ref();
                let percent = contents.map_or(0, |c| c.percent(opened.next));
                self.show_file(FileStage::Transcribing { percent });
            }
            Err(problem) if !local && can_step_in && problem != Problem::Cancelled => {
                log::info!("the other computer can't do it ({problem:?}); doing it here");
                self.ask_for_piece(true);
            }
            Err(problem) => {
                let remote = self.view.chosen().filter(|_| !local);
                let on = remote.map(|r| r.about.name.clone());
                let reason = explain(&problem, on.as_deref(), self.view.noun());
                let text = self.file_text();
                self.show_file(FileStage::Failed {
                    reason: capital(&reason),
                    more: match &text {
                        Some(_) => "This is the text up to there",
                        None => "The file is fine, so it’s worth another try",
                    },
                    again: true,
                    text,
                });
            }
        }
    }

    /// Goes on where it failed.
    pub(super) fn try_file_again(&mut self) {
        let Some(opened) = &self.opened else {
            return;
        };
        if let Some(contents) = &opened.contents {
            let percent = contents.percent(opened.next);
            self.show_file(FileStage::Transcribing { percent });
        }
    }

    fn file_done(&mut self, damaged: bool) {
        self.last_use = Instant::now();
        match self.file_text() {
            Some(text) => {
                // The audio is no longer needed, the text is in the view.
                self.opened = None;
                self.show_file(FileStage::Done { text, damaged });
            }
            None if damaged => self.file_useless(Unusable::Broken),
            None => self.file_useless(Unusable::Silent),
        }
    }

    fn file_useless(&mut self, why: Unusable) {
        self.opened = None;
        self.show_file(FileStage::Failed {
            reason: why.to_string(),
            more: why.more(),
            again: false,
            text: None,
        });
    }

    fn file_text(&self) -> Option<Arc<str>> {
        let text = segments::join(&self.opened.as_ref()?.texts);
        (!text.is_empty()).then(|| text.into())
    }

    fn show_file(&mut self, stage: FileStage) {
        if let Some(file) = &mut self.view.file {
            file.stage = stage;
        }
    }
}
