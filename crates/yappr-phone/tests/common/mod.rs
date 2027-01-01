//! Computers a phone can pair with, and what the phone says about them.
#![allow(dead_code)]

use std::{
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use yappr_core::{
    net::{
        code::Code,
        identity::{Clients, Identity},
        protocol::{About, Inserted, Kind, Manage, Status, Typing},
        server::{Host, InsertAnswer, Server},
    },
    worker::{Job, Worker, fake::Fixed},
};
use yappr_engine::catalog::catalog;
use yappr_phone::{Event, Phone, own};

pub struct Desk {
    worker: Worker,
    typed: Mutex<Vec<String>>,
    /// The languages of each recording.
    languages: Mutex<Vec<Vec<String>>>,
    /// How long typing takes.
    slow: Duration,
}

impl Host for Desk {
    fn transcribe(&self, job: Job) {
        self.languages.lock().unwrap().push(job.languages.clone());
        self.worker.submit(job);
    }
    fn prepare(&self) {}
    fn manage(&self, _: Manage) {}
    fn insert(&self, text: String, answer: InsertAnswer) {
        self.typed.lock().unwrap().push(text);
        let slow = self.slow;
        std::thread::spawn(move || {
            std::thread::sleep(slow);
            answer(Inserted::Typed);
        });
    }
    fn clients_changed(&self) {}
}

pub struct Computer {
    desk: Arc<Desk>,
    clients: Arc<Clients>,
    server: Option<Server>,
    pub status: tokio::sync::watch::Sender<Status>,
    _runtime: tokio::runtime::Runtime,
}

impl Computer {
    /// One that always hears `words`, with how many milliseconds that and
    /// typing take.
    pub fn new(dir: &Path, name: &str, words: &str, transcribing: u64, typing: u64) -> Self {
        let dir = dir.join(name);
        fs::create_dir_all(&dir).unwrap();
        let engine = Fixed::new(words, Duration::from_millis(transcribing));
        let worker = Worker::start(Box::new(engine), Some("m".into()), Duration::from_secs(60));
        let desk = Arc::new(Desk {
            worker,
            typed: Mutex::default(),
            languages: Mutex::default(),
            slow: Duration::from_millis(typing),
        });
        let runtime = yappr_link::runtime().unwrap();
        let status = tokio::sync::watch::channel(Status {
            typing: Typing::Allowed,
            ..Status::default()
        })
        .0;
        let clients = Arc::new(Clients::load(&dir).unwrap());
        let server = runtime
            .block_on(Server::start(
                Arc::new(Identity::load_or_create(&dir).unwrap()),
                clients.clone(),
                About {
                    name: name.into(),
                    kind: Kind::Computer,
                },
                0,
                desk.clone(),
                status.subscribe(),
            ))
            .unwrap();
        Self {
            desk,
            clients,
            server: Some(server),
            status,
            _runtime: runtime,
        }
    }

    pub fn port(&self) -> u16 {
        self.server.as_ref().unwrap().port()
    }

    /// One that leads to this port, which may be that of a cable.
    pub fn code(&self, port: u16) -> String {
        let here = [Ipv4Addr::LOCALHOST.into()];
        let mut code: Code = self.server.as_ref().unwrap().code_for(&here).unwrap().0;
        code.addresses = vec![format!("127.0.0.1:{port}")];
        code.to_string()
    }

    pub fn let_phone_type(&self) {
        let phone = self.clients.list()[0].id.clone();
        self.clients.let_type(&phone, true).unwrap();
    }

    pub fn turn_off(&mut self) {
        self.server = None;
    }

    pub fn languages(&self) -> Vec<Vec<String>> {
        self.desk.languages.lock().unwrap().clone()
    }

    pub fn typed(&self) -> Vec<String> {
        self.desk.typed.lock().unwrap().clone()
    }
}

pub type Events = Arc<Mutex<Vec<Event>>>;

pub fn folder() -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yappr-phone-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn listening(dir: &Path) -> (Phone, Events) {
    watched(Phone::open(&dir.join("phone"), "Pixel").unwrap())
}

/// A phone that can have a model of its own, which always hears `words`. The
/// last one is what its engine did.
pub fn with_engine(dir: &Path, words: &str) -> (Phone, Events, Arc<Mutex<Vec<String>>>) {
    with_engine_from(dir, words, "http://127.0.0.1:1")
}

/// The same, with models from this server.
pub fn with_engine_from(
    dir: &Path,
    words: &str,
    host: &str,
) -> (Phone, Events, Arc<Mutex<Vec<String>>>) {
    let dir = dir.join("phone");
    let engine = Fixed::new(words, Duration::ZERO);
    let log = engine.log.clone();
    let own = Some((own::store_from(&dir, host), Box::new(engine) as _));
    let (phone, events) = watched(Phone::open_with(&dir, "Pixel", own).unwrap());
    (phone, events, log)
}

/// Puts a model on the phone, or something that looks like one.
pub fn put_model(dir: &Path, id: &str, size: &str) -> PathBuf {
    let file = &catalog().get(id).unwrap().files[size];
    let store = own::store(&dir.join("phone"));
    fs::create_dir_all(store.dir()).unwrap();
    let path = store.dir().join(&file.filename);
    fs::File::create(&path).unwrap().set_len(file.size).unwrap();
    path
}

fn watched(phone: Phone) -> (Phone, Events) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    phone.watch(move |e| seen.lock().unwrap().push(e.clone()));
    (phone, events)
}

#[track_caller]
pub fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// How the dictation with this number ended.
#[track_caller]
pub fn end(events: &Events, id: u64) -> Event {
    until("end", || {
        let events = events.lock().unwrap();
        let end = events.iter().find(|e| match e {
            Event::Text { id: i, .. }
            | Event::There { id: i, .. }
            | Event::Nothing { id: i, .. }
            | Event::Failed { id: i, .. } => *i == id,
            _ => false,
        });
        end.cloned()
    })
}
