//! Sends finished texts through the user's plugins, as the last step before
//! they're used.
//!
//! Every text of this computer's user comes by here exactly once. What is
//! transcribed for a paired computer or phone doesn't: it has plugins of its
//! own, or none.

use super::{Event, Hub, NOTICE, Put, lock, spawn};
use crate::{
    dictation::{Id, Input},
    engine::CancelToken,
    insert::Way,
    net::server::InsertAnswer,
    paths::{Paths, private_dir},
    plugins::{self, Done, Found, Runner, Task, Times},
    settings::Settings,
    view::Notice,
};
use std::path::PathBuf;

/// Whose text it is, and with that what happens to it next.
pub(super) enum Whose {
    Dictation(Id),
    /// One in the history that was transcribed again.
    Entry(i64),
    /// Something said into a phone, for this computer's cursor.
    Phone(InsertAnswer),
}

pub(super) enum News {
    Found(Vec<Found>),
    Done(Whose, Done),
}

pub(super) struct Plugins {
    folder: PathBuf,
    runner: Runner,
    /// Texts on their way through.
    running: usize,
}

impl Plugins {
    pub(super) fn start(paths: &Paths) -> Self {
        let folder = paths.plugins();
        // One that is there may be a link to a folder with rights of its own.
        if !folder.exists()
            && let Err(e) = private_dir(&folder)
        {
            log::warn!("there is no folder for plugins: {e:#}");
        }
        Self {
            runner: Runner::start(folder.clone(), Times::default()),
            folder,
            running: 0,
        }
    }

    pub(super) fn shown(&self) -> plugins::Shown {
        plugins::Shown {
            folder: self.folder.clone(),
            ..Default::default()
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.running > 0
    }
}

impl Hub {
    /// Sends `text` on its way through the plugins. Without any it's
    /// [`Self::written`] at once. A text that has to stay as it is goes
    /// straight there.
    pub(super) fn write(&mut self, whose: Whose, text: String) {
        let settings = &self.view.settings;
        if settings.plugins.on.is_empty() || text.trim().is_empty() {
            return self.written(whose, text, None);
        }
        let cancel = match &whose {
            Whose::Dictation(id) => {
                let Some(job) = self.jobs.get_mut(id) else {
                    return;
                };
                job.before = Some(text.clone());
                job.cancel.clone()
            }
            Whose::Entry(_) | Whose::Phone(_) => CancelToken::new(),
        };
        let events = self.events.clone();
        self.plugins.running += 1;
        self.plugins.runner.run(Task {
            text,
            plugins: settings.plugins.on.clone(),
            context: plugins::context(settings),
            cancel,
            answer: Box::new(move |done| {
                let _ = events.send(Event::Plugins(News::Done(whose, done)));
            }),
        });
    }

    /// The text is ready. `before` is what it was before the plugins, if it
    /// went through any.
    fn written(&mut self, whose: Whose, text: String, before: Option<&str>) {
        match whose {
            Whose::Dictation(id) => self.input(Input::Transcribed {
                id,
                text: Some(text),
            }),
            Whose::Entry(entry) => {
                self.view.retrying.remove(&entry);
                let keep = self.view.settings.dictation.keep_history;
                let result = {
                    let history = lock(&self.history);
                    history
                        .resolve(entry, &text, keep)
                        .and_then(|()| history.set_original(entry, before.unwrap_or(&text)))
                };
                if let Err(e) = result {
                    log::warn!("{e:#}");
                }
                self.view.history += 1;
            }
            Whose::Phone(answer) => {
                let way = Way::from(&self.view.settings.dictation);
                // It came on one line, and stays on one whatever the way.
                let text = plugins::on_one_line(&text).into_owned();
                let _ = self.inserter.send(Put::FromPhone { text, way, answer });
            }
        }
    }

    pub(super) fn plugins_said(&mut self, news: News) {
        match news {
            News::Found(found) => self.view.plugins.found = Some(found),
            News::Done(whose, done) => {
                self.plugins.running -= 1;
                if let Whose::Dictation(id) = &whose
                    && !self.jobs.contains_key(id)
                {
                    // Cancelled in the meantime.
                    return;
                }
                self.judge(&done);
                self.written(whose, done.text, Some(&done.before));
            }
        }
    }

    /// Remembers which plugins failed, and says so.
    fn judge(&mut self, done: &Done) {
        let ran = |name: &String| {
            done.worked.contains(name) || done.troubles.iter().any(|t| t.name == *name)
        };
        let troubles = &mut self.view.plugins.troubles;
        troubles.retain(|t| !ran(&t.name));
        troubles.extend(done.troubles.iter().cloned());
        if let Some(first) = done.troubles.first() {
            let more = done.troubles.len() - 1;
            self.note(Notice::Plugin(first.clone(), more), Some(NOTICE));
        }
    }

    pub(super) fn look_at_plugins(&self) {
        let (folder, events) = (self.plugins.folder.clone(), self.events.clone());
        spawn("look at plugins", move || {
            let found = plugins::list(&folder);
            let _ = events.send(Event::Plugins(News::Found(found)));
        });
    }

    pub(super) fn plugins_changed(&mut self, now: &Settings) {
        let on = &now.plugins.on;
        // One that is switched on again starts afresh.
        self.view.plugins.troubles.retain(|t| on.contains(&t.name));
    }

    /// Nothing they started may outlive Yappr. A text they still had goes into
    /// the history the way it was.
    pub(super) fn stop_plugins(&mut self) {
        self.plugins.runner.finish();
        let jobs = self.jobs.iter();
        let mut unsaved: Vec<_> = jobs
            .filter_map(|(id, job)| Some((*id, job, job.before.as_deref()?)))
            .collect();
        unsaved.sort_by_key(|(id, ..)| *id);
        for (_, job, text) in unsaved {
            self.remember(job, text, None);
        }
    }
}
