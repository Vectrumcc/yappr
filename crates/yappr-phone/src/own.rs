//! The model on the phone itself, for when no computer can be reached. There is
//! one at most: getting another one replaces it.

use crate::lock;
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use yappr_engine::{
    catalog::{File, Model, catalog},
    download::{DownloadError, MODEL_HOST, Stop, Store, agent},
    engine::{CancelToken, EngineError},
    languages,
    worker::{Engine, Worker},
};
use yappr_link::{files::private_dir, request::Transcriber};

struct Candidate {
    id: &'static str,
    size: &'static str,
    /// The most it takes with pieces of `LONGEST_PIECE`, together with its file.
    memory: u64,
    /// The text takes about as long as speaking did.
    slow: bool,
}

const fn candidate(id: &'static str, size: &'static str, megabytes: u64) -> Candidate {
    Candidate {
        id,
        size,
        memory: megabytes * 1_000_000,
        slow: false,
    }
}

/// What is offered, best first. One that comes later is only shown if it is
/// smaller. docs/decisions.md has the measurements.
const OFFERED: [Candidate; 5] = [
    candidate("cohere-transcribe-2.0-nano", "Q4_K_M", 700),
    candidate("parakeet-tdt-0.6b-v3", "Q4_K_M", 1100),
    candidate("parakeet-tdt_ctc-110m", "Q4_K_M", 370),
    Candidate {
        slow: true,
        ..candidate("whisper-small", "Q4_K_M", 450)
    },
    candidate("whisper-base", "Q5_K_M", 250),
];
/// A model may take this part of all the memory a phone has. With more, it
/// would hardly ever find that much free.
const SHARE: u64 = 5;
/// Longer recordings are split at pauses, in seconds: models take more memory
/// for each second they hear at once.
pub const LONGEST_PIECE: f64 = 20.;
/// Loading takes less than a second, and a phone needs its memory.
const UNUSED: Duration = Duration::from_secs(30);
/// The screen doesn't need to know every kilobyte.
const TELL_EVERY: Duration = Duration::from_millis(200);

/// Where the models are, below the phone's folder.
pub fn store(dir: &Path) -> Store {
    store_from(dir, MODEL_HOST)
}

/// The same from another server, for tests.
pub fn store_from(dir: &Path, host: &str) -> Store {
    Store::new(dir.join("models"), host)
}

fn offered() -> impl Iterator<Item = (&'static Model, &'static File)> {
    OFFERED.iter().map(|c| {
        let model = catalog().get(c.id).expect("in the list; a test makes sure");
        (model, &model.files[c.size])
    })
}

fn candidate_of(id: &str) -> Option<&'static Candidate> {
    OFFERED.iter().find(|c| c.id == id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    /// Not on the phone, or only a part of it.
    Absent,
    Loading,
    Here,
}

/// A model as the screens show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub id: &'static str,
    pub name: &'static str,
    pub stage: Stage,
    /// In bytes, and how much of that is here.
    pub size: u64,
    pub have: u64,
    /// The names of those it knows, if they are few.
    pub languages: Vec<&'static str>,
    pub language_count: usize,
    /// What someone speaks that it doesn't know.
    pub lacks: Vec<&'static str>,
    /// Makes the fewest mistakes of those that are offered.
    pub best: bool,
    pub slow: bool,
    /// Why the last download ended early.
    pub problem: Option<&'static str>,
}

/// What the phone can do by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Own {
    /// The engine runs on this kind of phone.
    pub possible: bool,
    /// The name of the model that is here.
    pub model: Option<&'static str>,
    /// It does the work right now, because no computer can.
    pub working: bool,
}

struct Download {
    model: &'static Model,
    stop: Stop,
    have: u64,
}

#[derive(Default)]
struct State {
    model: Option<&'static Model>,
    download: Option<Download>,
    problem: Option<(&'static str, &'static str)>,
}

struct Shared {
    store: Store,
    /// All that the phone has.
    memory: u64,
    worker: Worker,
    state: Mutex<State>,
}

/// Everything about it. Shared by those who hold it.
#[derive(Clone)]
pub(crate) struct Models(Arc<Shared>);

impl Models {
    pub fn open(store: Store, engine: Box<dyn Engine>) -> anyhow::Result<Self> {
        Self::open_on(store, engine, memory("MemTotal:"))
    }

    fn open_on(store: Store, engine: Box<dyn Engine>, total: u64) -> anyhow::Result<Self> {
        private_dir(store.dir())?;
        let model = offered().map(|o| o.0).find(|m| store.is_installed(m));
        let engine = Box::new(Careful {
            engine,
            loaded: false,
            // What is free or can be freed without ending another app.
            free: || memory("MemAvailable:"),
        });
        Ok(Self(Arc::new(Shared {
            worker: Worker::start(engine, model.map(|m| m.id.clone()), UNUSED),
            store,
            memory: total,
            state: Mutex::new(State {
                model,
                ..State::default()
            }),
        })))
    }

    pub fn name(&self) -> Option<&'static str> {
        lock(&self.0.state).model.map(|m| m.name.as_str())
    }

    /// Whether it is any use for what is spoken here. Text from a model that
    /// knows none of the languages would only be nonsense.
    pub fn can(&self, spoken: &[String]) -> bool {
        lock(&self.0.state)
            .model
            .is_some_and(|m| spoken.is_empty() || spoken.iter().any(|l| m.code_for(l).is_some()))
    }

    /// Loads it, because its turn is about to come.
    pub fn prepare(&self) {
        self.0.worker.prepare();
    }

    pub fn transcriber(&self) -> &dyn Transcriber {
        &self.0.worker
    }

    /// Gives back its memory, after what it's doing now.
    pub fn free(&self) {
        self.0.worker.release();
    }

    /// A short choice for someone who speaks `spoken`: the best one, and
    /// smaller ones. What is on the phone is always in it.
    pub fn offers(&self, spoken: &[String]) -> Vec<Offer> {
        let state = lock(&self.0.state);
        let mut smallest = u64::MAX;
        let mut offers = Vec::new();
        for (model, file) in offered() {
            let size = file.size;
            let here = state.model.is_some_and(|m| m.id == model.id);
            let loading = state.download.as_ref().filter(|d| d.model.id == model.id);
            let have = match here {
                true => size,
                false => self.0.store.arrived(file).min(size),
            };
            let candidate = candidate_of(&model.id);
            let fits = candidate.is_some_and(|c| c.memory <= self.0.memory / SHARE)
                && match spoken {
                    [] => model.language_count() > 50,
                    spoken => model.knows_all(spoken),
                };
            if !(here || loading.is_some() || have > 0) && !(fits && size < smallest) {
                continue;
            }
            let best = fits && smallest == u64::MAX;
            if fits {
                smallest = smallest.min(size);
            }
            let name = |code: &String| languages::find(code).map(|l| l.name);
            let count = model.language_count();
            offers.push(Offer {
                id: &model.id,
                name: &model.name,
                stage: match (loading, here) {
                    (Some(_), _) => Stage::Loading,
                    (None, true) => Stage::Here,
                    (None, false) => Stage::Absent,
                },
                size,
                have: loading.map_or(have, |d| d.have),
                languages: match count {
                    ..=5 => model.languages.iter().filter_map(name).collect(),
                    _ => Vec::new(),
                },
                language_count: count,
                lacks: spoken
                    .iter()
                    .filter(|l| model.code_for(l).is_none())
                    .filter_map(name)
                    .collect(),
                best,
                slow: candidate.is_some_and(|c| c.slow),
                problem: state
                    .problem
                    .filter(|(id, _)| *id == model.id)
                    .map(|(_, problem)| problem),
            });
        }
        offers
    }

    /// Gets a model, or the rest of it. Does nothing if one is on its way
    /// already. `tell` hears of every step, and whether it was the last.
    pub fn download(&self, id: &str, tell: impl Fn(bool) + Send + 'static) {
        let Some((model, file)) = offered().find(|(m, _)| m.id == id) else {
            return;
        };
        let stop = Stop::default();
        {
            let mut state = lock(&self.0.state);
            if state.download.is_some() {
                return;
            }
            state.problem = None;
            state.download = Some(Download {
                model,
                stop: stop.clone(),
                have: 0,
            });
        }
        tell(false);
        let models = self.clone();
        std::thread::spawn(move || {
            let result = models.fetch(model, file, &stop, &|| tell(false));
            models.fetched(model, result);
            tell(true);
        });
    }

    fn fetch(
        &self,
        model: &'static Model,
        file: &'static File,
        stop: &Stop,
        tell: &dyn Fn(),
    ) -> Result<(), DownloadError> {
        let mut told = Instant::now();
        let mut progress = |have| {
            if let Some(download) = &mut lock(&self.0.state).download {
                download.have = have;
            }
            if told.elapsed() >= TELL_EVERY {
                told = Instant::now();
                tell();
            }
        };
        let store = &self.0.store;
        store.download_file(&agent(), model, file, stop, &mut progress)?;
        // Stopping counts until the end.
        if stop.is_stopped() {
            return Err(DownloadError::Cancelled);
        }
        Ok(())
    }

    fn fetched(&self, model: &'static Model, result: Result<(), DownloadError>) {
        let mut state = lock(&self.0.state);
        state.download = None;
        match result {
            Ok(()) => {
                state.model = Some(model);
                self.0.worker.use_model(Some(model.id.clone()));
                self.tidy(&state);
            }
            Err(DownloadError::Cancelled) => self.tidy(&state),
            // What has arrived stays, and the next try goes on from there.
            Err(e) => {
                log::warn!("the model can't be downloaded: {e}");
                let problem = match e {
                    DownloadError::DiskFull => "There isn’t enough free space on this phone.",
                    DownloadError::Damaged => "The file arrived damaged. Try again.",
                    DownloadError::File(_) => "The file can’t be saved on this phone.",
                    _ => "The connection was lost. You can go on where it stopped.",
                };
                state.problem = Some((&model.id, problem));
            }
        }
    }

    /// Stops the download. Nothing of it is kept.
    pub fn cancel(&self) {
        if let Some(download) = &lock(&self.0.state).download {
            download.stop.stop();
        }
    }

    /// Deletes a model, or what there is of it.
    pub fn delete(&self, id: &str) {
        let mut state = lock(&self.0.state);
        if state.download.is_some() {
            return;
        }
        state.problem.take_if(|(of, _)| *of == id);
        if state.model.take_if(|m| m.id == id).is_some() {
            // Whatever still waits for it is told that it's gone.
            self.0.worker.release();
        }
        self.tidy(&state);
    }

    /// Leaves only what the current model needs.
    fn tidy(&self, state: &State) {
        let current = state.model.map(|m| m.id.as_str());
        for (model, _) in offered() {
            if Some(model.id.as_str()) == current {
                continue;
            }
            let deleted: io::Result<()> = self.0.store.delete(model);
            if let Err(e) = deleted {
                log::error!("{} can't be deleted: {e}", model.id);
            }
        }
    }
}

/// A line of what Linux says about its memory, in bytes.
fn memory(line: &str) -> u64 {
    let info = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let line = info.lines().find_map(|l| l.strip_prefix(line));
    let kb = line.and_then(|l| l.trim().strip_suffix(" kB")?.parse::<u64>().ok());
    kb.map_or(u64::MAX, |kb| kb * 1024)
}

/// Looks for room before a model is loaded. Otherwise Android makes some by
/// ending apps, and the keyboard that someone is typing on could be one.
struct Careful {
    engine: Box<dyn Engine>,
    loaded: bool,
    free: fn() -> u64,
}

impl Careful {
    fn check(&self, model: &str) -> Result<(), EngineError> {
        let needed = candidate_of(model).map_or(0, |c| c.memory);
        if !self.loaded && (self.free)() < needed {
            log::warn!("there isn't enough memory for {model}");
            return Err(EngineError::OutOfMemory);
        }
        Ok(())
    }
}

impl Engine for Careful {
    fn load(&mut self, model: &str) -> Result<(), EngineError> {
        self.check(model)?;
        self.engine.load(model)?;
        self.loaded = true;
        Ok(())
    }

    fn transcribe(
        &mut self,
        model: &str,
        pcm: &[f32],
        languages: &[String],
        cancel: &CancelToken,
    ) -> Result<Option<String>, EngineError> {
        self.check(model)?;
        let result = self.engine.transcribe(model, pcm, languages, cancel);
        self.loaded = result.is_ok();
        result
    }

    fn unload(&mut self) {
        self.engine.unload();
        self.loaded = false;
    }

    fn measure(&mut self, model: &str, cancel: &CancelToken) -> Result<(), EngineError> {
        self.engine.measure(model, cancel)
    }
}

/// The folder for what the engine itself unpacks.
pub fn cache(dir: &Path) -> PathBuf {
    dir.join("engine")
}

#[cfg(test)]
mod tests {
    use super::*;
    use yappr_engine::worker::fake::Fixed;

    fn careful(free: fn() -> u64) -> (Careful, Arc<Mutex<Vec<String>>>) {
        let engine = Fixed::new("words", Duration::ZERO);
        let log = engine.log.clone();
        let engine = Careful {
            engine: Box::new(engine),
            loaded: false,
            free,
        };
        (engine, log)
    }

    #[test]
    fn a_model_is_not_loaded_without_room_for_it() {
        for model in &OFFERED {
            let (_, file) = offered().find(|(m, _)| m.id == model.id).unwrap();
            assert!(model.memory > file.size, "{}", model.id);
        }
        let (mut engine, log) = careful(|| 300_000_000);
        let no_room = engine.load("cohere-transcribe-2.0-nano");
        assert!(matches!(no_room, Err(EngineError::OutOfMemory)));
        let cancel = CancelToken::new();
        let no_room = engine.transcribe("whisper-small", &[0.; 16_000], &[], &cancel);
        assert!(matches!(no_room, Err(EngineError::OutOfMemory)));
        assert!(log.lock().unwrap().is_empty());
        engine.load("whisper-base").unwrap();
    }

    #[test]
    fn a_phone_with_little_memory_gets_smaller_ones() {
        let spoken = ["de".to_owned()];
        let offers = |gigabytes: u64| {
            let store = store(&std::env::temp_dir().join("yappr-phone-no-models"));
            let engine = Box::new(Fixed::new("words", Duration::ZERO));
            let models = Models::open_on(store, engine, gigabytes * 1_000_000_000).unwrap();
            let offers = models.offers(&spoken);
            assert!(offers.iter().skip(1).all(|o| !o.best) && offers[0].best);
            offers.iter().map(|o| o.id).collect::<Vec<_>>()
        };
        let all = [
            "cohere-transcribe-2.0-nano",
            "whisper-small",
            "whisper-base",
        ];
        assert_eq!(offers(4), all);
        assert_eq!(offers(3), all[1..]);
        assert_eq!(offers(2), all[2..]);
    }

    #[test]
    fn a_loaded_model_has_its_room_already() {
        let (mut engine, _) = careful(|| 0);
        engine.loaded = true;
        let cancel = CancelToken::new();
        let heard = engine.transcribe("whisper-base", &[0.1; 16_000], &[], &cancel);
        assert!(heard.unwrap().is_some());
        engine.unload();
        assert!(engine.load("whisper-base").is_err());
    }
}
