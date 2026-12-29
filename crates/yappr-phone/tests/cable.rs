//! A phone and a computer with a cable between them that can be pulled at the
//! worst moment. Whatever happens, no text is typed twice and none is lost.

use std::{
    fs,
    net::{Shutdown, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use yappr_core::{
    net::{
        identity::{Clients, Identity},
        protocol::{About, Inserted, Kind, Manage, Status, Typing},
        server::{Host, InsertAnswer, Server},
    },
    worker::{Job, Worker, fake::Fixed},
};
use yappr_phone::{Ended, Event, Phone, Place, State, To};

const WORDS: &str = "Hello there";

struct Desk {
    worker: Worker,
    typed: Mutex<Vec<String>>,
    /// How long typing takes.
    slow: Duration,
}

impl Host for Desk {
    fn transcribe(&self, job: Job) {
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

struct Cable {
    port: u16,
    cut: Arc<AtomicBool>,
    ends: Arc<Mutex<Vec<TcpStream>>>,
}

impl Cable {
    fn new(to: u16) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (cut, ends) = (Arc::new(AtomicBool::new(false)), Arc::default());
        let (is_cut, all): (_, Arc<Mutex<Vec<TcpStream>>>) = (cut.clone(), Arc::clone(&ends));
        std::thread::spawn(move || {
            for a in listener.incoming().flatten() {
                if is_cut.load(Ordering::SeqCst) {
                    continue;
                }
                let b = TcpStream::connect(("127.0.0.1", to)).unwrap();
                for (from, into) in [(&a, &b), (&b, &a)] {
                    let (mut from, mut into) =
                        (from.try_clone().unwrap(), into.try_clone().unwrap());
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut into);
                        let _ = into.shutdown(Shutdown::Both);
                    });
                }
                all.lock().unwrap().extend([a, b]);
            }
        });
        Self { port, cut, ends }
    }

    fn pull(&self) {
        self.cut.store(true, Ordering::SeqCst);
        for end in self.ends.lock().unwrap().drain(..) {
            let _ = end.shutdown(Shutdown::Both);
        }
    }

    fn plug_in(&self) {
        self.cut.store(false, Ordering::SeqCst);
    }
}

struct Room {
    dir: PathBuf,
    desk: Arc<Desk>,
    cable: Cable,
    phone: Phone,
    events: Arc<Mutex<Vec<Event>>>,
    _server: Server,
    _status: tokio::sync::watch::Sender<Status>,
    _runtime: tokio::runtime::Runtime,
}

fn listening(dir: &std::path::Path) -> (Phone, Arc<Mutex<Vec<Event>>>) {
    let phone = Phone::open(&dir.join("phone"), "Pixel").unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    phone.watch(move |e| seen.lock().unwrap().push(e.clone()));
    (phone, events)
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Room {
    fn new(transcribing: u64, typing: u64) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("yappr-phone-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let engine = Fixed::new(WORDS, Duration::from_millis(transcribing));
        let worker = Worker::start(Box::new(engine), Some("m".into()), Duration::from_secs(60));
        let desk = Arc::new(Desk {
            worker,
            typed: Mutex::default(),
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
                    name: "desktop".into(),
                    kind: Kind::Computer,
                },
                0,
                desk.clone(),
                status.subscribe(),
            ))
            .unwrap();
        let cable = Cable::new(server.port());
        let (phone, events) = listening(&dir);
        let mut code = server.code().0;
        code.addresses = vec![format!("127.0.0.1:{}", cable.port)];
        phone.pair(&code.to_string()).unwrap();
        // Only through the cable, and not past it.
        let file = dir.join("phone/servers.json");
        let mut paired: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        paired[0]["addresses"] = serde_json::json!([format!("127.0.0.1:{}", cable.port)]);
        fs::write(&file, paired.to_string()).unwrap();
        drop(phone);
        drop(events);
        clients
            .let_type(&clients.list()[0].id.clone(), true)
            .unwrap();
        let (phone, events) = listening(&dir);
        phone.enter(Place::App);
        let room = Self {
            dir,
            desk,
            cable,
            phone,
            events,
            _server: server,
            _status: status,
            _runtime: runtime,
        };
        until("connection", || {
            (room.phone.snapshot().typing == Typing::Allowed).then_some(())
        });
        room
    }

    fn typed(&self) -> usize {
        self.desk.typed.lock().unwrap().len()
    }

    /// Speaks for a third of a second and pulls the cable after `pull`
    /// milliseconds, counted from the first word.
    fn dictate(&self, to: To, pull: u64) -> u64 {
        let id = self.phone.start(Place::App, to, false).unwrap();
        let started = Instant::now();
        let mut pulled = false;
        let mut check = || {
            if !pulled && started.elapsed() >= Duration::from_millis(pull) {
                pulled = true;
                self.cable.pull();
            }
        };
        // Always the same amount of sound. Counted by the clock, a busy machine
        // would get less into it, and too little is taken for a tap.
        for n in 1..=17 {
            // 20 milliseconds of a loud tone.
            let frame: Vec<u8> = (0..320)
                .flat_map(|n| (((n as f32 * 0.2).sin() * 8000.) as i16).to_le_bytes())
                .collect();
            self.phone.audio(id, &frame);
            check();
            let next = started + Duration::from_millis(20 * n);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        self.phone.stop(id);
        while started.elapsed() < Duration::from_millis(pull) {
            std::thread::sleep(Duration::from_millis(1));
        }
        check();
        id
    }

    fn end(&self, id: u64) -> Event {
        until("end", || {
            let events = self.events.lock().unwrap();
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
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The phone knows the text or still has the recording.
fn nothing_is_lost(room: &Room, id: u64) {
    let entry = room.phone.history().into_iter().find(|e| e.id == id);
    let entry = entry.expect("an entry");
    let recording = room.dir.join(format!("phone/recordings/{id}.pcm"));
    match entry.text {
        Some(text) => assert_eq!(text, WORDS),
        None => assert!(entry.problem.is_some() && recording.exists()),
    }
}

#[test]
fn a_pulled_cable_never_types_twice_or_loses_anything() {
    // During the recording, the transcription, the typing, and after it.
    let moments = [50, 200, 330, 360, 420, 480, 520, 560, 620, 700, 900];
    std::thread::scope(|scope| {
        for pull in moments {
            scope.spawn(move || {
                let room = Room::new(120, 200);
                let id = room.dictate(To::Computer, pull);
                std::thread::sleep(Duration::from_millis(100));
                room.cable.plug_in();
                let Event::There { how, text, .. } = room.end(id) else {
                    // It was given up before there was a text.
                    assert_eq!(room.typed(), 0, "after {pull} ms");
                    return nothing_is_lost(&room, id);
                };
                std::thread::sleep(Duration::from_millis(500));
                let typed = room.typed();
                assert!(typed <= 1, "typed {typed} times after {pull} ms");
                match how {
                    Ended::Typed => assert_eq!((typed, text), (1, None)),
                    Ended::NotSent => {
                        assert_eq!((typed, text.as_deref()), (0, Some(WORDS)));
                    }
                    Ended::Unknown => assert_eq!(text.as_deref(), Some(WORDS)),
                    other => panic!("{other:?} after {pull} ms"),
                }
                nothing_is_lost(&room, id);
            });
        }
    });
}

#[test]
fn an_app_that_is_closed_while_recording_finds_the_recording_again() {
    let room = Room::new(50, 0);
    let id = room.phone.start(Place::Keyboard, To::Phone, false).unwrap();
    room.phone.audio(id, &[1; 32_000]);
    // As if Android had ended it: nothing is told to stop.
    let (again, events) = listening(&room.dir);
    let entry = again.history().remove(0);
    assert_eq!((entry.id, entry.busy, entry.text), (id, false, None));
    assert_eq!(entry.problem.as_deref(), Some("Yappr was closed too early"));
    again.enter(Place::App);
    until("connection", || {
        (again.snapshot().link == State::Connected).then_some(())
    });
    again.again(id).unwrap();
    until("text", || again.history().remove(0).text);
    assert!(
        !events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, Event::Text { .. })),
        "by now the cursor is somewhere else"
    );
}

#[test]
fn short_silent_cancelled_and_private_ones_leave_nothing() {
    let room = Room::new(20, 0);
    let recordings = || {
        fs::read_dir(room.dir.join("phone/recordings"))
            .unwrap()
            .count()
    };
    let start = |private| room.phone.start(Place::Bubble, To::Phone, private).unwrap();
    // A tap.
    let id = start(false);
    room.phone.audio(id, &[9; 3_200]);
    room.phone.stop(id);
    assert!(matches!(room.end(id), Event::Nothing { short: true, .. }));
    // Silence.
    let id = start(false);
    room.phone.audio(id, &[0; 32_000]);
    room.phone.stop(id);
    assert!(matches!(room.end(id), Event::Nothing { short: false, .. }));
    // Cancelled while speaking. Another one can start at once.
    let id = start(false);
    assert!(room.phone.start(Place::App, To::Phone, false).is_err());
    room.phone.audio(id, &[9; 32_000]);
    room.phone.cancel(id);
    // Into a private field: only until it's typed.
    let id = start(true);
    room.phone.audio(id, &[9; 32_000]);
    room.phone.stop(id);
    assert!(matches!(room.end(id), Event::Text { .. }));
    assert_eq!(room.phone.history().len(), 1);
    room.phone.typed(id);
    assert_eq!((room.phone.history().len(), recordings()), (0, 0));
}

#[test]
fn speaking_again_right_after_throwing_one_away_works() {
    let room = Room::new(0, 0);
    let mut before = 0;
    for _ in 0..60 {
        let id = room.phone.start(Place::App, To::Phone, false).unwrap();
        assert!(id > before, "every recording has a number of its own");
        before = id;
        room.phone.audio(id, &[9; 32_000]);
        room.phone.cancel(id);
    }
    let id = room.phone.start(Place::App, To::Phone, false).unwrap();
    assert!(id > before);
    room.phone.audio(id, &[9; 32_000]);
    room.phone.stop(id);
    assert!(matches!(room.end(id), Event::Text { .. }));
}

#[test]
fn a_history_that_is_off_only_keeps_what_failed() {
    let room = Room::new(20, 0);
    room.phone.change_settings(|s| s.keep_history = false);
    let id = room.dictate(To::Computer, 341);
    let _ = room.end(id);
    room.cable.plug_in();
    // Pulled right after speaking: it may have failed or not.
    match room.end(id) {
        Event::There {
            how: Ended::Typed, ..
        } => assert!(room.phone.history().is_empty()),
        _ => nothing_is_lost(&room, id),
    }
}
