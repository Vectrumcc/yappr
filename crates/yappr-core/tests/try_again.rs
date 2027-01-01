//! Trying an entry of the history again with another model: whatever happens
//! to it, the entry keeps its text, and dictations keep their model.

use std::{
    collections::HashMap,
    fs::{self, File},
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};
use yappr_core::{
    app::{App, Do, Parts},
    catalog::catalog,
    engine::{CancelToken, EngineError},
    handy::Places,
    history::{Entry, Second},
    insert::{Inserter, Outcome, Way},
    ipc::{Answer, Command as Key},
    media::{Id, Players, Tell},
    net::identity::about_this_computer,
    paths::Paths,
    recorder::{Microphone, OnAudio, OnLost},
    settings::Settings,
    view::{Attempt, Trouble},
    worker::{Engine, fake::always},
};

/// Starting the app looks for an old autostart entry, so each test runs in a
/// process of its own that can't find the real one.
fn alone(test: &str, run: impl FnOnce(&Path)) {
    const FOLDER: &str = "YAPPR_TEST_TRY_AGAIN_FOLDER";
    if let Some(folder) = std::env::var_os(FOLDER) {
        return run(Path::new(&folder));
    }
    let name = format!("yappr-again-{}-{test}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    fs::create_dir_all(&folder).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture"])
        .env_clear()
        .env("PATH", &folder)
        .env("HOME", &folder)
        .env(FOLDER, &folder)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&folder);
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}");
    let ran = String::from_utf8_lossy(&output.stdout).contains("1 passed");
    assert!(ran, "there is no test called {test}");
}

struct Nothing;

impl Players for Nothing {
    fn start(&mut self, _: Tell) {}
    fn look(&mut self) {}
    fn ask(&mut self, _: &Id) {}
    fn pause(&mut self, _: &Id) {}
    fn play(&mut self, _: &Id) {}
}

/// Hears a second of a tone at once.
struct Tone;

impl Microphone for Tone {
    fn start(&mut self, _: Option<&str>, mut on_audio: OnAudio, _: OnLost) -> anyhow::Result<()> {
        on_audio(&[0.1; 48_000]);
        Ok(())
    }
    fn stop(&mut self) {}
}

struct Cursor(Sender<String>);

impl Inserter for Cursor {
    fn insert(&mut self, text: &str, _: &Way) -> Outcome {
        self.0.send(text.to_owned()).unwrap();
        Outcome::Inserted
    }
}

const USUAL: &str = "whisper-tiny.en";
const OTHER: &str = "whisper-tiny";
/// Writes only when someone stops it, or never.
const SLOW: &str = "whisper-base";
const LARGE: &str = "whisper-small";
const BROKEN: &str = "whisper-base.en";
const DEAF: &str = "whisper-small.en";
/// Writes what is in the history already.
const SAME: &str = "canary-180m-flash";

const BEFORE: &str = "the text before";

#[derive(Clone, Default)]
struct Ears(Arc<Mutex<Vec<String>>>);

impl Engine for Ears {
    fn load(&mut self, _: &str) -> Result<(), EngineError> {
        Ok(())
    }
    fn transcribe(
        &mut self,
        model: &str,
        _: &[f32],
        _: &[String],
        cancel: &CancelToken,
    ) -> Result<Option<String>, EngineError> {
        self.0.lock().unwrap().push(model.to_owned());
        match model {
            SLOW => {
                while !cancel.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(EngineError::Cancelled)
            }
            LARGE => Err(EngineError::OutOfMemory),
            BROKEN => panic!("the engine crashed"),
            DEAF => Ok(None),
            SAME => Ok(Some(BEFORE.into())),
            model => Ok(Some(format!("words of {model}"))),
        }
    }
    fn unload(&mut self) {}
    fn measure(&mut self, _: &str, _: &CancelToken) -> Result<(), EngineError> {
        Ok(())
    }
}

struct Desk {
    app: App,
    paths: Paths,
    typed: Receiver<String>,
    heard: Ears,
    /// The file, as it was at the start.
    settings: Vec<u8>,
}

impl Desk {
    fn new(folder: &Path) -> Self {
        let paths = Paths::under(folder);
        paths.create().unwrap();
        fs::create_dir_all(&paths.runtime).unwrap();
        for id in [USUAL, OTHER, SLOW, LARGE, BROKEN, DEAF, SAME] {
            let model = catalog().get(id).unwrap().file();
            // Only the size counts, and nothing of it is on the disk.
            let file = File::create(paths.models().join(&model.filename)).unwrap();
            file.set_len(model.size).unwrap();
        }
        let settings = Settings {
            setup_done: true,
            model: Some(USUAL.into()),
            ..Default::default()
        };
        settings.save(&paths.settings()).unwrap();
        let (tx, typed) = channel();
        let heard = Ears::default();
        let app = App::start(Parts {
            about: about_this_computer(),
            paths: paths.clone(),
            microphone: Box::new(Tone),
            inserter: Box::new(Cursor(tx)),
            players: Box::new(Nothing),
            engine: Some(always(heard.clone())),
            model_host: "http://127.0.0.1:1".into(),
            updater: None,
            handy: Places::from_env(),
        })
        .unwrap();
        let desk = Self {
            settings: fs::read(paths.settings()).unwrap(),
            app,
            paths,
            typed,
            heard,
        };
        desk.until("the models", || desk.app.view().installed.len() == 7);
        desk
    }

    #[track_caller]
    fn until(&self, what: &str, mut check: impl FnMut() -> bool) {
        let started = Instant::now();
        while !check() {
            let attempts = &self.app.view().attempts;
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "waited for {what}: {attempts:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// An entry with a text and a recording.
    fn said(&self) -> i64 {
        self.app.history(|h| {
            let id = h.add(1, &[0.1; 16_000], BEFORE).unwrap();
            h.note_model(id, Some(USUAL));
            id
        })
    }

    fn entry(&self, id: i64) -> Option<Entry> {
        self.app.history(|h| h.get(id).unwrap())
    }

    fn attempts(&self) -> HashMap<i64, Attempt> {
        self.app.view().attempts.clone()
    }

    fn attempt(&self, entry: i64, model: &str) {
        self.app.act(Do::Attempt {
            entry,
            model: model.into(),
        });
    }

    /// The other model has begun.
    #[track_caller]
    fn until_heard(&self, model: &str) {
        self.until(model, || self.count(model) > 0);
    }

    fn count(&self, model: &str) -> usize {
        let heard = self.heard.0.lock().unwrap();
        heard.iter().filter(|m| *m == model).count()
    }

    #[track_caller]
    fn dictate(&self) {
        self.app.command(Key::Start, Answer::nobody());
        std::thread::sleep(Duration::from_millis(400));
        self.app.command(Key::Stop, Answer::nobody());
        let text = self.typed.recv_timeout(Duration::from_secs(10));
        assert_eq!(text.unwrap(), format!("words of {USUAL}"));
    }

    /// What must be the case after everything in here.
    #[track_caller]
    fn check_the_rest(&self) {
        let settings = &self.app.view().settings;
        assert_eq!(settings.model.as_deref(), Some(USUAL));
        assert_eq!(fs::read(self.paths.settings()).unwrap(), self.settings);
        // Only the dictation gets to the cursor.
        assert!(self.typed.try_recv().is_err());
        self.dictate();
        assert!(self.typed.try_recv().is_err());
    }
}

#[test]
fn both_texts_wait_for_a_decision() {
    alone("both_texts_wait_for_a_decision", |folder| {
        let desk = Desk::new(folder);
        for take_new in [false, true] {
            let id = desk.said();
            let before = desk.entry(id).unwrap();
            desk.attempt(id, OTHER);
            desk.until("the second text", || {
                desk.entry(id).unwrap().second.is_some()
            });
            let second = Second {
                model: OTHER.into(),
                text: format!("words of {OTHER}"),
            };
            let both = Entry {
                second: Some(second.clone()),
                ..before.clone()
            };
            assert_eq!(desk.entry(id).unwrap(), both);
            desk.until("the end", || desk.attempts().is_empty());
            let shown = desk.app.view().history;
            desk.app.act(Do::Settle {
                entry: id,
                take_new,
            });
            desk.until("the decision", || desk.app.view().history != shown);
            let after = if take_new {
                Entry {
                    text: Some(second.text),
                    model: Some(second.model),
                    ..before
                }
            } else {
                before
            };
            assert_eq!(desk.entry(id).unwrap(), after);
        }
        desk.check_the_rest();
    });
}

#[test]
fn a_failed_entry_gets_the_text_of_the_other_model() {
    alone(
        "a_failed_entry_gets_the_text_of_the_other_model",
        |folder| {
            let desk = Desk::new(folder);
            let pcm = [0.1; 16_000];
            let id = desk
                .app
                .history(|h| h.add_failed(1, &pcm, "desktop is off").unwrap());
            desk.attempt(id, OTHER);
            desk.until("the text", || desk.entry(id).unwrap().text.is_some());
            let entry = desk.entry(id).unwrap();
            assert_eq!(entry.text.unwrap(), format!("words of {OTHER}"));
            assert_eq!(entry.model.as_deref(), Some(OTHER));
            assert_eq!((entry.problem, entry.second), (None, None));
            desk.check_the_rest();
        },
    );
}

#[test]
fn a_failure_says_why_and_changes_nothing() {
    alone("a_failure_says_why_and_changes_nothing", |folder| {
        let desk = Desk::new(folder);
        let id = desk.said();
        let before = desk.entry(id);
        let ends_with = |model: &str, expected: Attempt| {
            desk.attempt(id, model);
            desk.until(model, || desk.attempts().get(&id) == Some(&expected));
            assert_eq!(desk.entry(id), before);
        };
        for (model, why) in [
            (LARGE, Trouble::OutOfMemory),
            (BROKEN, Trouble::Failed),
            (DEAF, Trouble::Silent),
            ("whisper-medium", Trouble::ModelGone),
        ] {
            let model = model.to_owned();
            ends_with(&model.clone(), Attempt::Failed { model, why });
        }
        let model = SAME.to_owned();
        ends_with(SAME, Attempt::Same { model });
        // Someone has read it.
        desk.app.act(Do::EndAttempt { entry: id });
        desk.until("the end", || desk.attempts().is_empty());
        let file = desk.app.history(|h| h.recording_file(id)).unwrap();
        fs::remove_file(file).unwrap();
        desk.attempt(id, OTHER);
        desk.until("the missing recording", || {
            let model = OTHER.to_owned();
            let why = Trouble::NoRecording;
            desk.attempts().get(&id) == Some(&Attempt::Failed { model, why })
        });
        assert_eq!(desk.entry(id).unwrap().text.as_deref(), Some(BEFORE));
        desk.check_the_rest();
    });
}

#[test]
fn cancelling_leaves_the_entry_as_it_was() {
    alone("cancelling_leaves_the_entry_as_it_was", |folder| {
        let desk = Desk::new(folder);
        let id = desk.said();
        let before = desk.entry(id);
        desk.attempt(id, SLOW);
        desk.until_heard(SLOW);
        assert!(desk.app.view().is_trying(id));
        // Someone clicks twice, or in two places.
        desk.attempt(id, SLOW);
        desk.attempt(id, OTHER);
        desk.app.act(Do::EndAttempt { entry: id });
        desk.until("the end", || desk.attempts().is_empty());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!((desk.count(SLOW), desk.count(OTHER)), (1, 0));
        assert_eq!(desk.entry(id), before);
        // It works the next time.
        desk.attempt(id, OTHER);
        desk.until("the second text", || {
            desk.entry(id).unwrap().second.is_some()
        });
        desk.check_the_rest();
    });
}

#[test]
fn a_dictation_doesnt_wait_for_it() {
    alone("a_dictation_doesnt_wait_for_it", |folder| {
        let desk = Desk::new(folder);
        let id = desk.said();
        desk.attempt(id, SLOW);
        desk.until_heard(SLOW);
        desk.dictate();
        // Then it starts over.
        desk.until("a second start", || desk.count(SLOW) == 2);
        assert!(desk.app.view().is_trying(id));
        desk.dictate();
        desk.app.act(Do::EndAttempt { entry: id });
        desk.until("the end", || desk.attempts().is_empty());
        desk.check_the_rest();
    });
}

#[test]
fn deleting_the_model_ends_it() {
    alone("deleting_the_model_ends_it", |folder| {
        let desk = Desk::new(folder);
        let id = desk.said();
        let before = desk.entry(id);
        desk.attempt(id, SLOW);
        desk.until_heard(SLOW);
        let model = SLOW.to_owned();
        desk.app.act(Do::Delete {
            model: model.clone(),
        });
        let why = Trouble::ModelGone;
        let gone = Attempt::Failed { model, why };
        desk.until("the message", || desk.attempts().get(&id) == Some(&gone));
        assert_eq!(desk.entry(id), before);
        desk.check_the_rest();
    });
}

#[test]
fn a_deleted_entry_stays_away() {
    alone("a_deleted_entry_stays_away", |folder| {
        let desk = Desk::new(folder);
        for everything in [false, true] {
            let (id, waits) = (desk.said(), desk.said());
            let begun = desk.count(SLOW);
            desk.attempt(id, SLOW);
            desk.until("the start", || desk.count(SLOW) > begun);
            desk.attempt(waits, OTHER);
            desk.app.history(|h| {
                if everything {
                    h.clear().unwrap();
                } else {
                    h.delete(id).unwrap().unwrap();
                }
            });
            desk.app.act(Do::HistoryChanged);
            desk.until("the end", || desk.attempts().is_empty());
            if everything {
                std::thread::sleep(Duration::from_millis(200));
                assert_eq!(desk.app.history(|h| h.count().unwrap()), 0);
            } else {
                // The other one isn't affected.
                assert_eq!(desk.entry(id), None);
                assert!(desk.entry(waits).unwrap().second.is_some());
            }
        }
        desk.check_the_rest();
    });
}

#[test]
fn ending_yappr_in_the_middle_leaves_the_entry_as_it_was() {
    alone(
        "ending_yappr_in_the_middle_leaves_the_entry_as_it_was",
        |folder| {
            let desk = Desk::new(folder);
            let (id, decided) = (desk.said(), desk.said());
            let before = desk.entry(id);
            desk.attempt(decided, OTHER);
            desk.until("the second text", || {
                desk.entry(decided).unwrap().second.is_some()
            });
            desk.attempt(id, SLOW);
            desk.until_heard(SLOW);
            desk.app.act(Do::Quit);
            desk.until("the end", || desk.app.view().quitting);
            drop(desk);
            let desk = Desk::new(folder);
            assert_eq!(desk.entry(id), before);
            assert!(desk.attempts().is_empty());
            // A text that waits for a decision still does.
            assert!(desk.entry(decided).unwrap().second.is_some());
            desk.check_the_rest();
        },
    );
}
