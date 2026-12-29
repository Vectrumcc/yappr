//! Everything the phone app decides. The app, its keyboard and its bubble run
//! in one process and share one [`Phone`]: one connection, one history.
//! Android's part only records, types and draws.
//!
//! No text is ever logged.

pub mod history;

use anyhow::{Context, Result};
use history::{Entry, History, Journal, SHORTEST, samples};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use yappr_link::{
    client::{self, Link, PairError, Put, Remote},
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
    /// The cursor of the paired computer.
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
    pub setup_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            languages: Vec::new(),
            keep_history: true,
            to_computer: true,
            setup_done: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Unpaired,
    Connecting,
    Connected,
    Off,
    /// It doesn't know this phone any more.
    NotPaired,
    PhoneTooOld,
    ComputerTooOld,
    WrongComputer,
}

/// Everything the screens show about the connection and the settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub link: State,
    /// The computer's name.
    pub computer: Option<String>,
    pub laptop: bool,
    pub version: Option<String>,
    pub typing: Typing,
    /// It is connected, but can't transcribe.
    pub no_model: bool,
    pub settings: Settings,
    pub phone: String,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cant {
    /// There is no computer to send it to.
    Unpaired,
    /// Something is being recorded already.
    Recording,
    /// The phone has no space left.
    Storage,
}

struct Job {
    place: Place,
    to: To,
    /// Said into a field that nothing should be remembered of.
    private: bool,
    recording: Arc<Recording>,
    cancel: CancelToken,
    journal: Option<Journal>,
}

struct Inner {
    history: History,
    settings: Settings,
    remote: Option<Arc<Remote>>,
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
    watchers: Mutex<Vec<Arc<Watcher>>>,
    levels: Levels,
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

/// What can't be saved is at least said in the log.
fn saved(result: Result<()>) {
    if let Err(e) = result {
        log::error!("{e:#}");
    }
}

impl Phone {
    /// `name` is what the computer calls this phone.
    pub fn open(dir: &Path, name: &str) -> Result<Self> {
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
                remote: None,
                places: HashSet::new(),
                arrivals: 0,
                jobs: HashMap::new(),
                recording: None,
            }),
            watchers: Mutex::default(),
            levels: Levels::default(),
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

    fn server(&self) -> Option<Server> {
        self.0.servers.list().into_iter().next()
    }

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

    /// The connection ends a little later, unless someone else needs it.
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
        inner.remote = None;
        true
    }

    fn connect(&self) -> Option<Arc<Remote>> {
        let server = self.server()?;
        let mut inner = lock(&self.0.inner);
        if inner.remote.is_none() {
            let shared = Arc::downgrade(&self.0);
            let remote = Remote::start(
                self.0.runtime.handle(),
                server,
                self.0.servers.clone(),
                self.0.about.clone(),
                move || {
                    if let Some(shared) = shared.upgrade() {
                        Phone(shared).tell_link();
                    }
                },
            );
            inner.remote = Some(Arc::new(remote));
        }
        inner.remote.clone()
    }

    /// Tries again now instead of at the next attempt.
    pub fn reconnect(&self) {
        let busy = {
            let mut inner = lock(&self.0.inner);
            let busy = !inner.jobs.is_empty();
            if !busy {
                inner.remote = None;
            }
            busy
        };
        if !busy {
            self.connect();
            self.tell_link();
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let server = self.server();
        let (settings, remote) = {
            let inner = lock(&self.0.inner);
            (inner.settings.clone(), inner.remote.clone())
        };
        let view = remote.map(|r| r.view());
        let link = match (&server, view.as_ref().map(|v| v.link)) {
            (None, _) => State::Unpaired,
            (_, None | Some(Link::Connecting)) => State::Connecting,
            (_, Some(Link::Connected)) => State::Connected,
            (_, Some(Link::Off)) => State::Off,
            (_, Some(Link::WrongCertificate)) => State::WrongComputer,
            (_, Some(Link::Refused(Refusal::YouAreTooOld))) => State::PhoneTooOld,
            (_, Some(Link::Refused(Refusal::IAmTooOld))) => State::ComputerTooOld,
            (_, Some(Link::Refused(Refusal::NotPaired))) => State::NotPaired,
            (_, Some(Link::Refused(_))) => State::Off,
        };
        let connected = link == State::Connected;
        let status = view.map(|v| v.status).filter(|_| connected);
        Snapshot {
            link,
            laptop: server.as_ref().is_some_and(|s| s.kind == Kind::Laptop),
            computer: server.map(|s| s.name),
            typing: status.as_ref().map(|s| s.typing).unwrap_or_default(),
            // The version comes first, the rest a moment later.
            no_model: status
                .as_ref()
                .is_some_and(|s| s.model.is_none() && s.machine != Default::default()),
            version: status.map(|s| s.version).filter(|v| !v.is_empty()),
            settings,
            phone: self.0.about.name.clone(),
        }
    }

    fn tell_link(&self) {
        self.tell(Event::Link(Box::new(self.snapshot())));
    }

    /// Pairs with the computer a code came from, instead of the one before.
    pub fn pair(&self, code: &str) -> Result<(), PairError> {
        let paired = client::pair(code, self.0.about.clone());
        let server = self.0.runtime.block_on(paired)?;
        for old in self.0.servers.list() {
            saved(self.0.servers.remove(&old.id));
        }
        saved(self.0.servers.put(server));
        self.reconnect_to_another();
        Ok(())
    }

    /// Forgets the computer. It keeps listing this phone until it's removed
    /// there.
    pub fn unpair(&self) {
        for old in self.0.servers.list() {
            saved(self.0.servers.remove(&old.id));
        }
        self.reconnect_to_another();
    }

    fn reconnect_to_another(&self) {
        // Whatever is still waiting for the old one is given up, which leaves
        // its recording in the history.
        let old = lock(&self.0.inner).remote.take();
        drop(old);
        self.connect();
        self.tell_link();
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
    }

    // --- Dictating ---

    /// Begins a recording. It works without a connection too: the computer
    /// may be back before the end, and otherwise the recording is kept.
    pub fn start(&self, place: Place, to: To, private: bool) -> Result<u64, Cant> {
        let remote = self.connect().ok_or(Cant::Unpaired)?;
        let recording = Recording::new();
        let cancel = CancelToken::new();
        let (id, languages) = {
            let mut inner = lock(&self.0.inner);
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
                    private,
                    recording: recording.clone(),
                    cancel: cancel.clone(),
                    journal: Some(journal),
                },
            );
            (id, listen_for(&inner.settings.languages))
        };
        self.0.levels.clear();
        self.request(&remote, id, recording, languages, cancel);
        self.tell(Event::History);
        Ok(id)
    }

    fn request(
        &self,
        remote: &Remote,
        id: u64,
        recording: Arc<Recording>,
        languages: Vec<String>,
        cancel: CancelToken,
    ) {
        let phone = self.clone();
        remote.transcribe(Request {
            recording,
            languages,
            cancel,
            answer: Box::new(move |answer| phone.answered(id, answer)),
        });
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
        if inner.recording == Some(id) {
            // It gave up before the end, for example because the recording is
            // too long for it. The microphone has nothing left to do.
            inner.recording = None;
        }
        let Some(mut job) = inner.jobs.remove(&id) else {
            return;
        };
        let place = job.place;
        let stopped = !job.recording.is_finished();
        job.journal = None;
        let computer = self
            .server()
            .map_or_else(|| "the computer".to_owned(), |s| s.name);
        let mut events = Vec::new();
        if stopped {
            events.push(Event::Stopped { id, place });
        }
        let text = match answer {
            Ok(text) => text.filter(|t| !t.trim().is_empty()),
            Err(Problem::Cancelled) => return,
            Err(problem) => {
                let problem = problem.explain(&computer);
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
        let remote = inner.remote.clone();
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

    // --- The history ---

    /// Newest first.
    pub fn history(&self) -> Vec<Entry> {
        lock(&self.0.inner).history.list().to_vec()
    }

    /// Transcribes a recording that failed. The text goes into the history,
    /// because by now the cursor is somewhere else.
    pub fn again(&self, id: u64) -> Result<(), Cant> {
        let remote = self.connect().ok_or(Cant::Unpaired)?;
        let (recording, cancel) = (|| {
            let mut inner = lock(&self.0.inner);
            if inner.jobs.contains_key(&id) {
                return None;
            }
            let pcm = inner.history.recording(id).ok()?;
            let recording = Recording::complete(pcm);
            let cancel = CancelToken::new();
            inner.jobs.insert(
                id,
                Job {
                    place: Place::App,
                    to: To::History,
                    private: false,
                    recording: recording.clone(),
                    cancel: cancel.clone(),
                    journal: None,
                },
            );
            saved(inner.history.change(id, |e| e.busy = true));
            Some((recording, cancel))
        })()
        .ok_or(Cant::Recording)?;
        let languages = listen_for(&lock(&self.0.inner).settings.languages);
        self.request(&remote, id, recording, languages, cancel);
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

/// As on the desktop: someone with one language gets whatever they speak.
fn listen_for(languages: &[String]) -> Vec<String> {
    match languages {
        [_] => Vec::new(),
        several => several.to_vec(),
    }
}
