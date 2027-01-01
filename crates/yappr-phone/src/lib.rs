//! Everything the phone app decides. The app, its keyboard and its bubble run
//! in one process and share one [`Phone`]: one connection to each paired
//! computer, one history. Android's part only records, types and draws.
//!
//! No text is ever logged.

pub mod history;
pub mod own;
pub mod taught;
pub mod typing;

use anyhow::{Context, Result};
use history::{Entry, History, Journal, SHORTEST, samples};
use own::{Models, Offer, Own};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use taught::{Taught, Word};
use typing::KeyboardSettings;
pub use yappr_engine::{download::Store, worker::Engine};
use yappr_link::{
    client::{self, Link, PairError, Put, Remote, View},
    files::write_private,
    levels::Levels,
    paired::{Server, Servers},
    protocol::{About, Inserted, Kind, Refusal, Typing},
    recording::Recording,
    request::{Answer, CancelToken, Problem, Request, Transcriber},
};

/// As on the desktop.
pub const LONGEST: Duration = Duration::from_secs(300);
/// Text fields come and go. The connection waits this long for the next one.
const LINGER: Duration = Duration::from_secs(20);

/// Where on the phone someone speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    App,
    Keyboard,
    Bubble,
}

/// Where the text should go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum To {
    /// Whoever recorded gets it, and types or copies it.
    Phone,
    /// The cursor of the computer that is chosen when speaking starts.
    Computer,
    /// Only the history, when trying again.
    History,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub languages: Vec<String>,
    pub keep_history: bool,
    /// What the switch on the Dictation page was left at.
    pub to_computer: bool,
    /// The chosen computer's id, see [`Phone::choose`]. Without one, or if it's
    /// gone, it is the one paired first.
    pub computer: Option<String>,
    pub setup_done: bool,
    pub keyboard: KeyboardSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            languages: Vec::new(),
            keep_history: true,
            to_computer: true,
            computer: None,
            setup_done: false,
            keyboard: KeyboardSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Connecting,
    Connected,
    Off,
    /// It doesn't know this phone any more.
    NotPaired,
    PhoneTooOld,
    ComputerTooOld,
    WrongComputer,
}

/// A paired computer as the screens show it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub laptop: bool,
    pub link: State,
    pub version: Option<String>,
    pub typing: Typing,
    /// It is connected, but can't transcribe.
    pub no_model: bool,
}

impl Computer {
    fn new(server: Server, view: Option<View>) -> Self {
        let link = match view.as_ref().map(|v| v.link) {
            None | Some(Link::Connecting) => State::Connecting,
            Some(Link::Connected) => State::Connected,
            Some(Link::Off) => State::Off,
            Some(Link::WrongCertificate) => State::WrongComputer,
            Some(Link::Refused(Refusal::YouAreTooOld)) => State::PhoneTooOld,
            Some(Link::Refused(Refusal::IAmTooOld)) => State::ComputerTooOld,
            Some(Link::Refused(Refusal::NotPaired)) => State::NotPaired,
            Some(Link::Refused(_)) => State::Off,
        };
        let status = view
            .map(|v| v.status)
            .filter(|_| link == State::Connected)
            .unwrap_or_default();
        Self {
            id: server.id,
            name: server.name,
            laptop: server.kind == Kind::Laptop,
            link,
            typing: status.typing,
            // The version comes first, the rest a moment later.
            no_model: status.model.is_none() && status.machine != Default::default(),
            version: Some(status.version).filter(|v| !v.is_empty()),
        }
    }

    fn can_transcribe(&self) -> bool {
        self.link == State::Connected && !self.no_model
    }
}

/// Everything the screens show about the computers and the settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    /// The one paired first comes first.
    pub computers: Vec<Computer>,
    /// The id of the one whose cursor is meant. Only that one ever types.
    pub chosen: Option<String>,
    /// The id of the one that transcribes: the chosen one, or another while
    /// that one can't. Nobody while the phone does it.
    pub transcriber: Option<String>,
    pub own: Own,
    pub settings: Settings,
    pub phone: String,
}

impl Snapshot {
    fn find(&self, id: Option<&String>) -> Option<&Computer> {
        self.computers.iter().find(|c| Some(&c.id) == id)
    }

    pub fn chosen(&self) -> Option<&Computer> {
        self.find(self.chosen.as_ref())
    }

    pub fn transcriber(&self) -> Option<&Computer> {
        self.find(self.transcriber.as_ref())
    }

    /// Who else can transcribe, the chosen one first.
    fn another(&self, tried: &[String]) -> Option<&Computer> {
        self.chosen()
            .into_iter()
            .chain(&self.computers)
            .find(|c| c.can_transcribe() && !tried.contains(&c.id))
    }
}

/// How a text for the computer's cursor ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ended {
    Typed,
    /// On the computer's clipboard.
    CopiedThere,
    Failed,
    NotAllowed,
    Locked,
    NotSent,
    /// It may be there or not.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Event {
    Link(Box<Snapshot>),
    /// The microphone has to stop: the longest recording was reached.
    Stopped {
        id: u64,
        place: Place,
    },
    /// Type this, or copy it, and say so with [`Phone::typed`].
    Text {
        id: u64,
        place: Place,
        text: String,
    },
    /// What became of it on the computer. With a text, it has to be copied
    /// here, because it isn't certain to be there.
    There {
        id: u64,
        place: Place,
        computer: String,
        how: Ended,
        text: Option<String>,
    },
    /// Nobody spoke, or only for a moment.
    Nothing {
        id: u64,
        place: Place,
        short: bool,
    },
    /// The recording is in the history.
    Failed {
        id: u64,
        place: Place,
        problem: String,
    },
    /// Read it again.
    History,
    /// The words someone added, see [`Phone::words`].
    Words,
    /// The models for the phone itself, see [`Phone::models`].
    Models,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cant {
    /// There is no computer to send it to, and no model here.
    Unpaired,
    /// Something is being recorded already.
    Recording,
    /// The phone has no space left.
    Storage,
}

/// Who should have the text ready.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Turn {
    /// By its id.
    Computer(String),
    Phone,
}

impl Turn {
    fn computer(&self) -> Option<String> {
        match self {
            Self::Computer(id) => Some(id.clone()),
            Self::Phone => None,
        }
    }
}

struct Job {
    place: Place,
    to: To,
    /// Whose cursor it is for. Stays the same if someone chooses another one
    /// meanwhile.
    target: Option<Computer>,
    turn: Turn,
    /// The ids of the computers that were asked for the text.
    asked: Vec<String>,
    /// Those of them that had the whole recording, or can't do it at all. The
    /// others may be back by the end of it.
    failed: Vec<String>,
    /// The phone has tried it too.
    tried_here: bool,
    /// Why there was no text: the phone's reason if it tried, or else that of
    /// the first computer.
    problem: Option<String>,
    /// Said into a field that nothing should be remembered of.
    private: bool,
    recording: Arc<Recording>,
    cancel: CancelToken,
    journal: Option<Journal>,
}

struct Inner {
    history: History,
    settings: Settings,
    /// The connections, by the computer's id. While someone is on the screen
    /// there is one to each, so that it's known who is there.
    remotes: HashMap<String, Arc<Remote>>,
    /// Who is on the screen.
    places: HashSet<Place>,
    /// Counts up when someone arrives, so that an old goodbye is ignored.
    arrivals: u64,
    jobs: HashMap<u64, Job>,
    recording: Option<u64>,
}

type Watcher = Box<dyn Fn(&Event) + Send + Sync>;

struct Shared {
    dir: PathBuf,
    about: About,
    servers: Arc<Servers>,
    runtime: tokio::runtime::Runtime,
    inner: Mutex<Inner>,
    /// Locked after `inner`, if both are.
    taught: Mutex<Taught>,
    /// Held while their file is written.
    words_file: Mutex<()>,
    watchers: Mutex<Vec<Arc<Watcher>>>,
    levels: Levels,
    /// None on phones the engine can't run on.
    models: Option<Models>,
}

#[derive(Clone)]
pub struct Phone(Arc<Shared>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn milliseconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What someone speaks into `place`.
fn languages(settings: &Settings, place: Place) -> Vec<String> {
    match place {
        Place::Keyboard => settings.keyboard.spoken(&settings.languages),
        _ => typing::listen_for(&settings.languages),
    }
}

/// The same for the phone's own model. Someone with one language may speak any
/// other to a computer, but a small model isn't good at telling them apart.
fn languages_here(settings: &Settings, place: Place) -> Vec<String> {
    let spoken = languages(settings, place);
    if spoken.is_empty() {
        settings.languages.clone()
    } else {
        spoken
    }
}

/// What can't be saved is at least said in the log.
fn saved(result: Result<()>) {
    if let Err(e) = result {
        log::error!("{e:#}");
    }
}

impl Phone {
    /// `name` is what the computer calls this phone.
    pub fn open(dir: &Path, name: &str) -> Result<Self> {
        Self::open_with(dir, name, None)
    }

    /// The same for a phone that can have a model of its own. The engine runs
    /// what is in the store, see [`own::store`].
    pub fn open_with(
        dir: &Path,
        name: &str,
        own: Option<(Store, Box<dyn Engine>)>,
    ) -> Result<Self> {
        let models = own.and_then(|(store, engine)| {
            let opened = Models::open(store, engine);
            // The rest of the app is worth having without it.
            opened.map_err(|e| log::error!("{e:#}")).ok()
        });
        let history = History::load(dir)?;
        let settings = fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Ok(Self(Arc::new(Shared {
            dir: dir.to_owned(),
            about: About {
                name: name.to_owned(),
                kind: Kind::Phone,
            }
            .cleaned(),
            servers: Arc::new(Servers::load(dir)?),
            runtime: yappr_link::runtime().context("can't start the network threads")?,
            inner: Mutex::new(Inner {
                history,
                settings,
                remotes: HashMap::new(),
                places: HashSet::new(),
                arrivals: 0,
                jobs: HashMap::new(),
                recording: None,
            }),
            taught: Mutex::new(Taught::load(dir)),
            words_file: Mutex::default(),
            watchers: Mutex::default(),
            levels: Levels::default(),
            models,
        })))
    }

    /// Calls `f` for everything that happens, from another thread.
    pub fn watch(&self, f: impl Fn(&Event) + Send + Sync + 'static) {
        lock(&self.0.watchers).push(Arc::new(Box::new(f)));
    }

    /// Never while `inner` is locked: watchers may ask for something.
    fn tell(&self, event: Event) {
        let watchers = lock(&self.0.watchers).clone();
        watchers.iter().for_each(|w| w(&event));
    }

    pub fn levels(&self) -> &Levels {
        &self.0.levels
    }

    // --- The connection ---

    /// Someone is on the screen and may want to speak.
    pub fn enter(&self, place: Place) {
        {
            let mut inner = lock(&self.0.inner);
            inner.places.insert(place);
            inner.arrivals += 1;
        }
        self.connect();
        self.tell_link();
    }

    /// The connections end a little later, unless someone else needs them.
    pub fn leave(&self, place: Place) {
        let arrivals = {
            let mut inner = lock(&self.0.inner);
            inner.places.remove(&place);
            inner.arrivals
        };
        let phone = self.clone();
        self.0.runtime.spawn(async move {
            loop {
                tokio::time::sleep(LINGER).await;
                if phone.hang_up(arrivals) {
                    return;
                }
            }
        });
    }

    /// Whether this is settled.
    fn hang_up(&self, arrivals: u64) -> bool {
        let mut inner = lock(&self.0.inner);
        if inner.arrivals != arrivals || !inner.places.is_empty() {
            return true;
        }
        if !inner.jobs.is_empty() {
            return false;
        }
        inner.remotes.clear();
        drop(inner);
        self.free_memory();
        true
    }

    /// To every computer there is no connection to yet.
    fn connect(&self) {
        let mut inner = lock(&self.0.inner);
        for server in self.0.servers.list() {
            inner.remotes.entry(server.id.clone()).or_insert_with(|| {
                let shared = Arc::downgrade(&self.0);
                Arc::new(Remote::start(
                    self.0.runtime.handle(),
                    server,
                    self.0.servers.clone(),
                    self.0.about.clone(),
                    move || {
                        if let Some(shared) = shared.upgrade() {
                            Phone(shared).tell_link();
                        }
                    },
                ))
            });
        }
    }

    /// Tries again now instead of at the next attempt.
    pub fn reconnect(&self) {
        {
            let mut inner = lock(&self.0.inner);
            if !inner.jobs.is_empty() {
                return;
            }
            let connected = |r: &Remote| r.view().link == Link::Connected;
            inner.remotes.retain(|_, remote| connected(remote));
        }
        self.connect();
        self.tell_link();
    }

    pub fn snapshot(&self) -> Snapshot {
        self.look(&lock(&self.0.inner))
    }

    fn look(&self, inner: &Inner) -> Snapshot {
        let computers: Vec<Computer> = self
            .0
            .servers
            .list()
            .into_iter()
            .map(|server| {
                let view = inner.remotes.get(&server.id).map(|r| r.view());
                Computer::new(server, view)
            })
            .collect();
        let wanted = inner.settings.computer.as_ref();
        let chosen = computers
            .iter()
            .find(|c| Some(&c.id) == wanted)
            .or(computers.first())
            .map(|c| c.id.clone());
        let mut snapshot = Snapshot {
            computers,
            transcriber: chosen.clone(),
            chosen,
            own: Own {
                possible: self.0.models.is_some(),
                model: self.0.models.as_ref().and_then(Models::name),
                working: false,
            },
            settings: inner.settings.clone(),
            phone: self.0.about.name.clone(),
        };
        // While it isn't known yet whether the chosen one is there, it gets
        // the chance. Otherwise others would step in whenever the app opens.
        if snapshot
            .chosen()
            .is_some_and(|c| c.link == State::Connecting)
        {
            return snapshot;
        }
        if let Some(able) = snapshot.another(&[]) {
            snapshot.transcriber = Some(able.id.clone());
        } else if self.can_here(&inner.settings, Place::App) {
            snapshot.transcriber = None;
            snapshot.own.working = true;
        }
        snapshot
    }

    /// Whether the phone has a model that is any use for what is spoken there.
    fn can_here(&self, settings: &Settings, place: Place) -> bool {
        let models = self.0.models.as_ref();
        models.is_some_and(|m| m.can(&languages_here(settings, place)))
    }

    fn tell_link(&self) {
        self.share_words();
        self.tell(Event::Link(Box::new(self.snapshot())));
    }

    // --- Words ---

    /// Those that were added on purpose, here or on a computer.
    pub fn words(&self) -> Vec<Word> {
        lock(&self.0.taught).all()
    }

    /// False if it can't be one.
    pub fn teach(&self, word: &str) -> bool {
        let added = lock(&self.0.taught).add(word);
        if added {
            self.words_changed();
            self.share_words();
        }
        added
    }

    /// On all computers too, as soon as they're there.
    pub fn unteach(&self, word: &str) {
        let computers = self.0.servers.list().into_iter().map(|s| s.id);
        lock(&self.0.taught).delete(word, computers);
        self.words_changed();
        self.share_words();
    }

    fn words_changed(&self) {
        {
            let _file = lock(&self.0.words_file);
            let (file, bytes) = lock(&self.0.taught).to_save();
            saved(write_private(&file, &bytes));
        }
        self.tell(Event::Words);
    }

    /// Hears what the computers have, and tells them what they lack.
    fn share_words(&self) {
        let remotes = lock(&self.0.inner).remotes.clone();
        let mut new = false;
        for (id, remote) in remotes {
            let view = remote.view();
            let mut taught = lock(&self.0.taught);
            if view.link != Link::Connected {
                taught.lost(&id);
                continue;
            }
            let (tell, changed) = taught.heard(&id, &view.status);
            drop(taught);
            new |= changed;
            tell.into_iter().for_each(|what| remote.manage(what));
        }
        if new {
            self.words_changed();
        }
    }

    /// Pairs with the computer a code came from, next to those there are, and
    /// chooses it.
    pub fn pair(&self, code: &str) -> Result<(), PairError> {
        let paired = client::pair(code, self.0.about.clone());
        let server = self.0.runtime.block_on(paired)?;
        let id = server.id.clone();
        saved(self.0.servers.put(server));
        // If it was paired before, that connection has the old key.
        let old = lock(&self.0.inner).remotes.remove(&id);
        drop(old);
        self.connect();
        self.change_settings(|s| s.computer = Some(id));
        Ok(())
    }

    /// Forgets a computer. It keeps listing this phone until it's removed
    /// there.
    pub fn unpair(&self, id: &str) {
        let was_chosen = self.snapshot().chosen.as_deref() == Some(id);
        saved(self.0.servers.remove(id));
        // What is still waiting for it goes to another one or stays in the
        // history.
        let old = lock(&self.0.inner).remotes.remove(id);
        drop(old);
        let forgot = lock(&self.0.taught).forget(id);
        if forgot {
            self.words_changed();
        }
        let others = !self.0.servers.list().is_empty();
        self.change_settings(|s| {
            if was_chosen {
                s.computer = None;
                // Nobody chose the cursor of the next one.
                s.to_computer &= !others;
            }
        });
    }

    /// Text goes to this computer's cursor from now on. It also transcribes, if
    /// it can.
    pub fn choose(&self, id: &str) {
        self.change_settings(|s| {
            s.computer = Some(id.to_owned());
            s.to_computer = true;
        });
    }

    pub fn change_settings(&self, f: impl FnOnce(&mut Settings)) {
        let bytes = {
            let mut inner = lock(&self.0.inner);
            f(&mut inner.settings);
            serde_json::to_vec_pretty(&inner.settings)
        };
        if let Ok(bytes) = bytes {
            saved(write_private(&self.0.dir.join("settings.json"), &bytes));
        }
        self.tell_link();
        // Which models fit depends on the languages.
        self.tell(Event::Models);
    }

    // --- Dictating ---

    /// Begins a recording. It works without a connection too: a computer may be
    /// back before the end, and otherwise the recording is kept.
    pub fn start(&self, place: Place, to: To, private: bool) -> Result<u64, Cant> {
        self.connect();
        let id = {
            let mut inner = lock(&self.0.inner);
            let now = self.look(&inner);
            let turn = self.first(&inner, &now, place)?;
            if inner.recording.is_some() {
                return Err(Cant::Recording);
            }
            let (id, journal) = inner.history.begin(milliseconds()).map_err(|e| {
                log::error!("{e:#}");
                Cant::Storage
            })?;
            inner.recording = Some(id);
            inner.jobs.insert(
                id,
                Job {
                    place,
                    to,
                    target: now.chosen().filter(|_| to == To::Computer).cloned(),
                    asked: turn.computer().into_iter().collect(),
                    turn,
                    failed: Vec::new(),
                    tried_here: false,
                    problem: None,
                    private,
                    recording: Recording::new(),
                    cancel: CancelToken::new(),
                    journal: Some(journal),
                },
            );
            id
        };
        self.0.levels.clear();
        self.ask(id);
        self.tell(Event::History);
        Ok(id)
    }

    /// Whose turn it is at the beginning.
    fn first(&self, inner: &Inner, now: &Snapshot, place: Place) -> Result<Turn, Cant> {
        match &now.transcriber {
            Some(id) => Ok(Turn::Computer(id.clone())),
            None if self.can_here(&inner.settings, place) => Ok(Turn::Phone),
            None => Err(Cant::Unpaired),
        }
    }

    /// Asks whoever's turn it is for the text. Never while `inner` is locked:
    /// the answer may come at once.
    fn ask(&self, id: u64) {
        let (remote, request) = {
            let inner = lock(&self.0.inner);
            let Some(job) = inner.jobs.get(&id) else {
                return;
            };
            let Turn::Computer(computer) = &job.turn else {
                let recording = job.recording.clone();
                drop(inner);
                if let Some(models) = &self.0.models {
                    models.prepare();
                }
                let phone = self.clone();
                return recording.when_finished(move |_| phone.ask_here(id));
            };
            let remote = inner.remotes.get(computer).cloned();
            let languages = languages(&inner.settings, job.place);
            (remote, self.request(id, job, languages))
        };
        match remote {
            Some(remote) => remote.transcribe(request),
            None => (request.answer)(Err(Problem::Unreachable)),
        }
    }

    fn request(&self, id: u64, job: &Job, languages: Vec<String>) -> Request {
        let phone = self.clone();
        Request {
            recording: job.recording.clone(),
            languages,
            cancel: job.cancel.clone(),
            answer: Box::new(move |answer| phone.answered(id, answer)),
        }
    }

    /// The recording is complete and it's the phone's turn. But if a computer
    /// is there by now, that one is still the better choice.
    fn ask_here(&self, id: u64) {
        let request = {
            let mut inner = lock(&self.0.inner);
            let now = self.look(&inner);
            let Inner { jobs, settings, .. } = &mut *inner;
            let Some(job) = jobs.get_mut(&id) else {
                return;
            };
            if let Some(computer) = now.another(&job.failed) {
                job.asked.push(computer.id.clone());
                job.turn = Turn::Computer(computer.id.clone());
                None
            } else {
                job.tried_here = true;
                let languages = languages_here(settings, job.place);
                Some(self.request(id, job, languages))
            }
        };
        match (request, &self.0.models) {
            (Some(request), Some(models)) => models.transcriber().transcribe(request),
            (Some(request), None) => (request.answer)(Err(Problem::NoModel)),
            (None, _) => self.ask(id),
        }
    }

    /// What the microphone heard: 16 kHz, one channel, 16 bits.
    pub fn audio(&self, id: u64, pcm: &[u8]) {
        let heard = samples(pcm);
        let (place, full) = {
            let mut inner = lock(&self.0.inner);
            if inner.recording != Some(id) {
                return;
            }
            let Some(job) = inner.jobs.get_mut(&id) else {
                return;
            };
            if let Some(journal) = &mut job.journal
                && let Err(e) = journal.add(pcm)
            {
                // It goes on in memory.
                log::error!("the recording can't be saved: {e}");
                job.journal = None;
            }
            job.recording.push(&heard);
            (job.place, job.recording.length() >= LONGEST)
        };
        self.0.levels.push(&heard);
        if full {
            self.tell(Event::Stopped { id, place });
            self.stop(id);
        }
    }

    /// That was all. The text comes as an event.
    pub fn stop(&self, id: u64) {
        let (recording, place) = {
            let mut inner = lock(&self.0.inner);
            if inner.recording != Some(id) {
                return;
            }
            inner.recording = None;
            let Some(job) = inner.jobs.get_mut(&id) else {
                return;
            };
            job.journal = None;
            (job.recording.clone(), job.place)
        };
        if recording.length().as_secs_f64() < SHORTEST {
            self.cancel(id);
            self.tell(Event::Nothing {
                id,
                place,
                short: true,
            });
        } else {
            recording.finish();
        }
    }

    /// Throws a recording away, or stops waiting for its text.
    pub fn cancel(&self, id: u64) {
        let job = {
            let mut inner = lock(&self.0.inner);
            inner.recording.take_if(|r| *r == id);
            let Some(job) = inner.jobs.remove(&id) else {
                return;
            };
            if job.to == To::History {
                // It was there before.
                saved(inner.history.change(id, |e| e.busy = false));
            } else {
                saved(inner.history.remove(id));
            }
            job
        };
        job.cancel.cancel();
        job.recording.finish();
        self.tell(Event::History);
    }

    /// Only the first answer counts, because it takes the job away.
    fn answered(&self, id: u64, answer: Answer) {
        let mut inner = lock(&self.0.inner);
        let Some(mut job) = inner.jobs.remove(&id) else {
            return;
        };
        if let Err(problem) = &answer
            && *problem != Problem::Cancelled
        {
            let now = self.look(&inner);
            match &job.turn {
                Turn::Computer(asked) => {
                    let name = now
                        .find(Some(asked))
                        .map_or("the computer", |c| c.name.as_str());
                    job.problem.get_or_insert_with(|| problem.explain(name));
                    if *problem != Problem::Unreachable || job.recording.is_finished() {
                        job.failed.push(asked.clone());
                    }
                }
                Turn::Phone => job.problem = Some(problem.explain("this phone")),
            }
            // Any of the computers may transcribe, and the phone if none can.
            // The recording is complete here, or still growing, so the next one
            // gets all of it.
            let next = match now.another(&job.asked) {
                _ if *problem == Problem::TooLong => None,
                Some(other) => {
                    job.asked.push(other.id.clone());
                    Some(Turn::Computer(other.id.clone()))
                }
                None if !job.tried_here && self.can_here(&inner.settings, job.place) => {
                    Some(Turn::Phone)
                }
                None => None,
            };
            if let Some(turn) = next {
                job.turn = turn;
                inner.jobs.insert(id, job);
                drop(inner);
                return self.ask(id);
            }
        }
        // If it gave up before the end, for example because the recording is
        // too long for it, the microphone has nothing left to do.
        inner.recording.take_if(|r| *r == id);
        let place = job.place;
        let stopped = !job.recording.is_finished();
        job.journal = None;
        let mut events = Vec::new();
        if stopped {
            events.push(Event::Stopped { id, place });
        }
        let text = match answer {
            Ok(text) => text.filter(|t| !t.trim().is_empty()),
            Err(Problem::Cancelled) => return,
            Err(_) => {
                let problem = job.problem.unwrap_or_default();
                saved(inner.history.change(id, |e| {
                    e.problem = Some(problem.clone());
                    e.busy = false;
                }));
                drop(inner);
                events.push(Event::Failed { id, place, problem });
                events.push(Event::History);
                events.into_iter().for_each(|e| self.tell(e));
                return;
            }
        };
        let Some(text) = text else {
            saved(inner.history.remove(id));
            drop(inner);
            events.push(Event::Nothing {
                id,
                place,
                short: false,
            });
            events.push(Event::History);
            events.into_iter().for_each(|e| self.tell(e));
            return;
        };
        let text = text.trim().to_owned();
        // Saved first: whatever happens next, the text isn't lost.
        saved(inner.history.change(id, |e| {
            e.text = Some(text.clone());
            e.problem = None;
            e.busy = false;
        }));
        let forget = job.private || !inner.settings.keep_history;
        // Only the one it was meant for, whoever transcribed it.
        let target = job.target.clone();
        let remote = target.as_ref().and_then(|t| inner.remotes.get(&t.id));
        let remote = remote.cloned();
        // Still a job, so that the connection stays and `typed` knows it.
        let to = job.to;
        job.private = forget;
        if to != To::History {
            inner.jobs.insert(id, job);
        }
        drop(inner);
        events.push(Event::History);
        events.into_iter().for_each(|e| self.tell(e));
        match to {
            To::History => {}
            To::Phone => self.tell(Event::Text { id, place, text }),
            To::Computer => {
                let computer = target.map_or_else(|| "the computer".to_owned(), |t| t.name);
                let phone = self.clone();
                let kept = text.clone();
                let put = move |put| phone.put(id, place, computer, kept, put);
                match remote {
                    Some(remote) => remote.insert(text, Box::new(put)),
                    None => put(Put::NotSent),
                }
            }
        }
    }

    /// The text is at the phone's cursor or on its clipboard.
    pub fn typed(&self, id: u64) {
        self.finish(id, None);
    }

    fn put(&self, id: u64, place: Place, computer: String, text: String, put: Put) {
        let how = match put {
            Put::Answered(Inserted::Typed) => Ended::Typed,
            Put::Answered(Inserted::Copied) => Ended::CopiedThere,
            Put::Answered(Inserted::NotAllowed) => Ended::NotAllowed,
            Put::Answered(Inserted::Locked) => Ended::Locked,
            Put::Answered(Inserted::Failed) => Ended::Failed,
            Put::NotSent => Ended::NotSent,
            Put::Unknown => Ended::Unknown,
        };
        let there = matches!(how, Ended::Typed | Ended::CopiedThere);
        if there {
            self.finish(id, Some(&computer));
        }
        self.tell(Event::There {
            id,
            place,
            computer,
            how,
            text: (!there).then_some(text),
        });
    }

    fn finish(&self, id: u64, typed_on: Option<&str>) {
        {
            let mut inner = lock(&self.0.inner);
            let Some(job) = inner.jobs.remove(&id) else {
                return;
            };
            if job.private {
                saved(inner.history.remove(id));
            } else if let Some(name) = typed_on {
                saved(
                    inner
                        .history
                        .change(id, |e| e.typed_on = Some(name.to_owned())),
                );
            }
        }
        self.tell(Event::History);
    }

    // --- The phone's own model ---

    /// A short choice of models for the languages someone speaks, or nothing if
    /// the engine doesn't run on this phone.
    pub fn models(&self) -> Vec<Offer> {
        let spoken = lock(&self.0.inner).settings.languages.clone();
        let models = self.0.models.as_ref();
        models.map_or_else(Vec::new, |m| m.offers(&spoken))
    }

    /// Gets a model, which then takes the place of the one that is here.
    pub fn download_model(&self, id: &str) {
        let Some(models) = &self.0.models else {
            return;
        };
        let shared = Arc::downgrade(&self.0);
        models.download(id, move |done| {
            let Some(phone) = shared.upgrade().map(Phone) else {
                return;
            };
            phone.tell(Event::Models);
            if done {
                phone.tell_link();
            }
        });
    }

    /// Stops the download and throws away what has arrived.
    pub fn cancel_model(&self) {
        if let Some(models) = &self.0.models {
            models.cancel();
        }
    }

    pub fn delete_model(&self, id: &str) {
        if let Some(models) = &self.0.models {
            models.delete(id);
            self.tell(Event::Models);
            self.tell_link();
        }
    }

    /// Android needs memory, or nobody is speaking any more.
    pub fn free_memory(&self) {
        if let Some(models) = &self.0.models {
            models.free();
        }
    }

    // --- The history ---

    /// Newest first.
    pub fn history(&self) -> Vec<Entry> {
        lock(&self.0.inner).history.list().to_vec()
    }

    /// Transcribes a recording that failed. The text goes into the history,
    /// because by now the cursor is somewhere else.
    pub fn again(&self, id: u64) -> Result<(), Cant> {
        self.connect();
        {
            let mut inner = lock(&self.0.inner);
            let turn = self.first(&inner, &self.look(&inner), Place::App)?;
            if inner.jobs.contains_key(&id) {
                return Err(Cant::Recording);
            }
            let pcm = inner.history.recording(id).map_err(|_| Cant::Recording)?;
            inner.jobs.insert(
                id,
                Job {
                    place: Place::App,
                    to: To::History,
                    target: None,
                    asked: turn.computer().into_iter().collect(),
                    turn,
                    failed: Vec::new(),
                    tried_here: false,
                    problem: None,
                    private: false,
                    recording: Recording::complete(pcm),
                    cancel: CancelToken::new(),
                    journal: None,
                },
            );
            saved(inner.history.change(id, |e| e.busy = true));
        }
        self.ask(id);
        self.tell(Event::History);
        Ok(())
    }

    pub fn delete(&self, id: u64) {
        {
            let mut inner = lock(&self.0.inner);
            if inner.jobs.contains_key(&id) {
                return;
            }
            saved(inner.history.remove(id));
        }
        self.tell(Event::History);
    }

    pub fn clear_history(&self) {
        saved(lock(&self.0.inner).history.clear());
        self.tell(Event::History);
    }
}
