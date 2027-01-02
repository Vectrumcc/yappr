//! The phone's own model, for when no computer can be reached.

mod common;

use common::{
    Computer, Events, end, folder, listening, put_model, until, with_engine, with_engine_from,
};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use yappr_phone::{Cant, Ended, Event, Phone, Place, State, To, own::Stage};

const BASE: (&str, &str) = ("whisper-base", "Q5_K_M");
const NANO: (&str, &str) = ("cohere-transcribe-2.0-nano", "Q4_K_M");

struct Away {
    dir: PathBuf,
    phone: Phone,
    events: Events,
    /// What the phone's engine did.
    log: Arc<Mutex<Vec<String>>>,
}

impl Away {
    fn new(model: Option<(&str, &str)>) -> Self {
        Self::hearing(model, "Heard by phone")
    }

    fn hearing(model: Option<(&str, &str)>, words: &str) -> Self {
        let dir = folder();
        if let Some((id, size)) = model {
            put_model(&dir, id, size);
        }
        let (phone, events, log) = with_engine(&dir, words);
        phone.enter(Place::App);
        speaks(&phone, &["de"]);
        Self {
            dir,
            phone,
            events,
            log,
        }
    }

    fn pair(&self, name: &str) -> Computer {
        let computer = Computer::new(&self.dir, name, &format!("Heard by {name}"), 0, 0);
        self.phone.pair(&computer.code(computer.port())).unwrap();
        computer.let_phone_type();
        self.wait_for(State::Connected);
        computer
    }

    fn wait_for(&self, link: State) {
        until("this link", || {
            (self.phone.snapshot().chosen()?.link == link).then_some(())
        });
    }

    fn begin(&self, place: Place, to: To) -> u64 {
        let id = self.phone.start(place, to, false).unwrap();
        self.phone.audio(id, &[9; 32_000]);
        id
    }

    fn dictate(&self, place: Place, to: To) -> Event {
        let id = self.begin(place, to);
        self.phone.stop(id);
        end(&self.events, id)
    }

    fn worked(&self) -> bool {
        let log = self.log.lock().unwrap();
        log.iter().any(|l| l.starts_with("transcribe"))
    }
}

impl Drop for Away {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn speaks(phone: &Phone, languages: &[&str]) {
    let languages = languages.iter().map(|&l| l.to_owned()).collect();
    phone.change_settings(|s| s.languages = languages);
}

#[track_caller]
fn text(event: Event) -> String {
    match event {
        Event::Text { text, .. } => text,
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn problem(event: Event) -> String {
    match event {
        Event::Failed { problem, .. } => problem,
        other => panic!("{other:?}"),
    }
}

/// The ids of the offered models, and whether each is the best one.
fn offered(phone: &Phone) -> Vec<(&'static str, bool)> {
    phone.models().iter().map(|m| (m.id, m.best)).collect()
}

#[test]
fn without_any_computer_the_phone_does_it_everywhere() {
    let away = Away::new(Some(BASE));
    let now = away.phone.snapshot();
    assert!(now.own.possible && now.own.working);
    assert_eq!(now.own.model, Some("Whisper Base"));
    for place in [Place::App, Place::Keyboard, Place::Bubble] {
        away.phone.enter(place);
        assert_eq!(text(away.dictate(place, To::Phone)), "Heard by phone");
    }
}

#[test]
fn the_model_is_loaded_while_someone_speaks() {
    let away = Away::new(Some(BASE));
    let id = away.begin(Place::App, To::Phone);
    until("load", || {
        let log = away.log.lock().unwrap();
        (log.first()? == "load whisper-base").then_some(())
    });
    assert!(!away.worked());
    away.phone.stop(id);
    assert_eq!(text(end(&away.events, id)), "Heard by phone");
}

#[test]
fn without_a_model_or_a_computer_nothing_is_recorded() {
    for phone in [
        with_engine(&folder(), "Never").0,
        listening(&folder()).0,
        // This one knows only English.
        {
            let dir = folder();
            put_model(&dir, "parakeet-tdt_ctc-110m", "Q4_K_M");
            let phone = with_engine(&dir, "Never").0;
            speaks(&phone, &["de"]);
            phone
        },
    ] {
        phone.enter(Place::App);
        assert!(!phone.snapshot().own.working);
        let refused = phone.start(Place::App, To::Phone, false);
        assert_eq!(refused, Err(Cant::Unpaired));
        assert!(phone.history().is_empty());
    }
}

#[test]
fn a_computer_comes_first_and_the_phone_steps_in_when_it_is_gone() {
    let away = Away::new(Some(BASE));
    let mut desk = away.pair("desk");
    assert!(!away.phone.snapshot().own.working);
    assert_eq!(text(away.dictate(Place::App, To::Phone)), "Heard by desk");
    assert!(!away.worked());

    // It disappears while someone speaks.
    let id = away.begin(Place::App, To::Phone);
    desk.turn_off();
    away.phone.stop(id);
    assert_eq!(text(end(&away.events, id)), "Heard by phone");
    away.phone.typed(id);

    away.wait_for(State::Off);
    let now = away.phone.snapshot();
    assert!(now.own.working && now.transcriber.is_none());
    assert_eq!(text(away.dictate(Place::App, To::Phone)), "Heard by phone");
}

#[test]
fn text_for_the_cursor_of_a_computer_that_is_off_goes_nowhere_else() {
    let away = Away::new(Some(BASE));
    let other = away.pair("other");
    let mut desk = away.pair("desk");
    desk.turn_off();
    away.wait_for(State::Off);
    drop(other);
    until("nobody else", || {
        away.phone.snapshot().own.working.then_some(())
    });
    match away.dictate(Place::App, To::Computer) {
        Event::There {
            computer,
            how,
            text,
            ..
        } => {
            assert_eq!((computer.as_str(), how), ("desk", Ended::NotSent));
            assert_eq!(text.as_deref(), Some("Heard by phone"));
        }
        other => panic!("{other:?}"),
    }
    assert!(desk.typed().is_empty());
}

#[test]
fn a_computer_that_comes_while_someone_speaks_still_does_it() {
    let away = Away::new(Some(BASE));
    let id = away.begin(Place::App, To::Phone);
    let _desk = away.pair("desk");
    away.phone.stop(id);
    assert_eq!(text(end(&away.events, id)), "Heard by desk");
    assert!(!away.worked());
}

#[test]
fn the_phone_takes_over_from_a_computer_whose_model_fails() {
    let away = Away::new(Some(BASE));
    let desk = Computer::new(&away.dir, "desk", "fail", 0, 0);
    away.phone.pair(&desk.code(desk.port())).unwrap();
    away.wait_for(State::Connected);
    assert_eq!(text(away.dictate(Place::App, To::Phone)), "Heard by phone");
}

#[test]
fn a_recording_nobody_could_do_waits_for_a_model() {
    let away = Away::new(None);
    let mut desk = away.pair("desk");
    desk.turn_off();
    away.wait_for(State::Off);
    let failed = away.dictate(Place::App, To::Phone);
    assert_eq!(problem(failed), "desk didn’t answer");
    let entry = away.phone.history().remove(0);
    assert!(entry.problem.is_some());

    // The model arrives, here with a new start of the app.
    put_model(&away.dir, BASE.0, BASE.1);
    let (phone, _, _) = with_engine(&away.dir, "Heard by phone");
    phone.enter(Place::App);
    phone.again(entry.id).unwrap();
    until("text", || {
        let entry = phone.history().remove(0);
        (entry.text.as_deref() == Some("Heard by phone") && !entry.busy).then_some(())
    });
}

#[test]
fn the_recording_stays_if_the_phone_fails_too() {
    let away = Away::hearing(Some(BASE), "fail");
    let failed = away.dictate(Place::Keyboard, To::Phone);
    assert_eq!(problem(failed), "the model on this phone failed");
    let id = away.phone.history()[0].id;
    let recording = away.dir.join(format!("phone/recordings/{id}.pcm"));
    assert!(recording.exists());
}

#[test]
fn the_memory_can_be_had_back() {
    let away = Away::new(Some(BASE));
    away.dictate(Place::App, To::Phone);
    assert_ne!(away.log.lock().unwrap().last().unwrap(), "unload");
    away.phone.free_memory();
    until("free memory", || {
        let log = away.log.lock().unwrap();
        (log.last().map(String::as_str) == Some("unload")).then_some(())
    });
    // The next one loads it again.
    assert_eq!(text(away.dictate(Place::App, To::Phone)), "Heard by phone");
}

#[test]
fn the_choice_is_short_and_fits_the_languages() {
    let away = Away::new(None);
    let phone = &away.phone;
    let whispers = [("whisper-small", false), ("whisper-base", false)];
    speaks(phone, &["en"]);
    assert_eq!(
        offered(phone),
        [
            (NANO.0, true),
            ("parakeet-tdt_ctc-110m", false),
            ("whisper-base", false)
        ]
    );
    for languages in [&["de"][..], &["de", "en"], &["pl"]] {
        speaks(phone, languages);
        assert_eq!(offered(phone)[0], (NANO.0, true));
        assert_eq!(offered(phone)[1..], whispers);
    }
    // One that the best model doesn't know.
    speaks(phone, &["de", "sv"]);
    assert_eq!(offered(phone)[0], ("parakeet-tdt-0.6b-v3", true));
    assert_eq!(offered(phone)[1..], whispers);
    for languages in [&["de", "tr"][..], &[]] {
        speaks(phone, languages);
        assert_eq!(
            offered(phone),
            [("whisper-small", true), ("whisper-base", false)]
        );
        assert!(phone.models()[0].slow && !phone.models()[1].slow);
        assert!(phone.models()[0].language_count > 90);
        assert!(phone.models()[0].languages.is_empty());
    }
    assert!(phone.models().iter().all(|m| m.stage == Stage::Absent));
    // Phones without the engine have nothing to choose.
    assert!(listening(&folder()).0.models().is_empty());
}

#[test]
fn the_model_that_is_here_stays_in_the_list() {
    let away = Away::new(Some(NANO));
    speaks(&away.phone, &["de", "sv"]);
    let models = away.phone.models();
    let nano = models.iter().find(|m| m.id == NANO.0).unwrap();
    assert_eq!((nano.stage, nano.best), (Stage::Here, false));
    assert_eq!(nano.lacks, ["Swedish"]);
    assert_eq!(models.len(), 4);
}

/// Sends as much as is asked for, but nonsense, and then waits. Knows how many
/// asked.
fn server(most: usize) -> (String, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
            *count.lock().unwrap() += 1;
            let size = yappr_engine::catalog::catalog()
                .models
                .iter()
                .flat_map(|m| m.files.values())
                .find(|f| request.contains(&f.filename))
                .unwrap()
                .size as usize;
            std::thread::spawn(move || {
                let head = format!("HTTP/1.1 200 X\r\nContent-Length: {size}\r\n\r\n");
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&vec![7; most.min(size)]);
                if most < size {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                }
            });
        }
    });
    (host, asked)
}

#[test]
fn a_download_can_be_watched_and_cancelled() {
    let dir = folder();
    put_model(&dir, NANO.0, NANO.1);
    let (host, asked) = server(5_000_000);
    let (phone, events, _) = with_engine_from(&dir, "Heard by phone", &host);
    speaks(&phone, &["de"]);
    let base = || {
        let models = phone.models();
        models.into_iter().find(|m| m.id == BASE.0).unwrap()
    };
    phone.download_model(BASE.0);
    until("progress", || {
        (base().stage == Stage::Loading && base().have >= 4_000_000).then_some(())
    });
    // A second one has to wait, and the other model still works.
    phone.download_model(BASE.0);
    phone.delete_model(NANO.0);
    assert_eq!(phone.snapshot().own.model, Some("Cohere Transcribe 2 Nano"));
    phone.cancel_model();
    until("end", || (base().stage == Stage::Absent).then_some(()));
    assert_eq!((base().have, base().problem), (0, None));
    assert_eq!(*asked.lock().unwrap(), 1);
    assert_eq!(fs::read_dir(dir.join("phone/models")).unwrap().count(), 1);
    let told = |e: &Event| matches!(e, Event::Models);
    assert!(events.lock().unwrap().iter().filter(|e| told(e)).count() >= 3);

    phone.delete_model(NANO.0);
    assert_eq!(phone.snapshot().own.model, None);
    assert_eq!(fs::read_dir(dir.join("phone/models")).unwrap().count(), 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_damaged_download_is_not_used() {
    let dir = folder();
    let (host, _) = server(usize::MAX);
    let (phone, _, _) = with_engine_from(&dir, "Never", &host);
    speaks(&phone, &["de"]);
    phone.download_model(BASE.0);
    let base = || phone.models().pop().unwrap();
    let problem = until("problem", || base().problem);
    assert_eq!(problem, "The file arrived damaged. Try again.");
    assert_eq!((base().id, base().stage), (BASE.0, Stage::Absent));
    assert_eq!(phone.snapshot().own.model, None);
    assert_eq!(fs::read_dir(dir.join("phone/models")).unwrap().count(), 0);
    let _ = fs::remove_dir_all(dir);
}
