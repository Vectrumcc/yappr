//! Updating the app from a pretended GitHub, with a key made for each test and
//! a pretended Android.
#![cfg(debug_assertions)]

mod common;

use common::Computer;
use minisign::KeyPair;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Cursor, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use yappr_phone::{
    Event, Phone, Place, State, To,
    update::{App, Outcome, Problem, Source, Step, Updates, View, file_name, trusted_comment},
};

const NEW: &str = "1.5.0";

#[derive(Default)]
struct Site {
    releases: Vec<Value>,
    files: Vec<(String, Vec<u8>)>,
    /// Instead of the list.
    status: Option<u16>,
    /// Everything that was asked for, with its headers.
    asked: Vec<String>,
    /// Ends the next APK halfway.
    cut: bool,
    /// Milliseconds before each piece of an APK.
    slow: u64,
}

struct GitHub {
    address: String,
    keys: KeyPair,
    site: Arc<Mutex<Site>>,
}

fn answer(mut stream: TcpStream, site: &Mutex<Site>) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request = String::new();
    while !request.ends_with("\r\n\r\n") {
        if reader.read_line(&mut request).ok()? == 0 {
            return None;
        }
    }
    let path = request.split(' ').nth(1)?.to_owned();
    let (status, body, cut, slow) = {
        let mut site = site.lock().unwrap();
        site.asked.push(request);
        if path.starts_with("/releases") {
            let list = serde_json::to_vec(&site.releases).unwrap();
            (site.status.unwrap_or(200), list, false, 0)
        } else {
            let file = site.files.iter().find(|(name, _)| *name == path);
            let body = file.map(|(_, body)| body.clone());
            let apk = path.ends_with(".apk");
            let cut = apk && std::mem::take(&mut site.cut);
            let status = if body.is_some() { 200 } else { 404 };
            let slow = if apk { site.slow } else { 0 };
            (status, body.unwrap_or_default(), cut, slow)
        }
    };
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .ok()?;
    let end = if cut { body.len() / 2 } else { body.len() };
    for piece in body[..end].chunks(64 << 10) {
        std::thread::sleep(Duration::from_millis(slow));
        stream.write_all(piece).ok()?;
    }
    Some(())
}

impl GitHub {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let site: Arc<Mutex<Site>> = Arc::default();
        let github = Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            keys: keys(),
            site: site.clone(),
        };
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let site = site.clone();
                std::thread::spawn(move || answer(stream.unwrap(), &site));
            }
        });
        github
    }

    fn change<T>(&self, f: impl FnOnce(&mut Site) -> T) -> T {
        f(&mut self.site.lock().unwrap())
    }

    /// Whatever GitHub would have, named by its tag.
    fn list(&self, tag: &str, assets: &[(String, usize)], more: Value) {
        let assets: Vec<_> = assets
            .iter()
            .map(|(name, size)| json!({ "name": name, "size": size }))
            .collect();
        let mut release = json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": false,
            "body": "**It flies.** And more.\n\n**It sings.**",
            "assets": assets,
        });
        let release_fields = release.as_object_mut().unwrap();
        release_fields.extend(more.as_object().unwrap().clone());
        self.change(|s| s.releases.insert(0, release));
    }

    fn put(&self, version: &str, name: &str, body: &[u8]) {
        let path = format!("/download/v{version}/{name}");
        self.change(|s| {
            s.files.retain(|(p, _)| *p != path);
            s.files.push((path, body.to_vec()));
        });
    }

    /// A finished release with a signed APK.
    fn release(&self, version: &str) -> Vec<u8> {
        let apk = apk(version);
        let comment = trusted_comment(&version.parse().unwrap());
        self.release_as(version, &apk, &sign(&self.keys, &apk, &comment));
        apk
    }

    fn release_as(&self, version: &str, apk: &[u8], signature: &str) {
        let name = file_name(&version.parse().unwrap());
        let signed = format!("{name}.minisig");
        self.put(version, &name, apk);
        self.put(version, &signed, signature.as_bytes());
        let assets = [(name, apk.len()), (signed, signature.len())];
        self.list(&format!("v{version}"), &assets, json!({}));
    }

    fn source(&self) -> Source {
        self.source_with(None)
    }

    fn source_with(&self, free: Option<fn(&Path) -> u64>) -> Source {
        let key = self.keys.pk.to_box().unwrap().to_string();
        Source::pretended(&self.address, &key, free).unwrap()
    }

    fn asked(&self, what: &str) -> usize {
        self.change(|s| s.asked.iter().filter(|a| a.contains(what)).count())
    }
}

#[track_caller]
fn becomes(what: &str, check: impl Fn() -> bool) {
    common::until(what, || check().then_some(()));
}

fn keys() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap()
}

fn sign(keys: &KeyPair, bytes: &[u8], comment: &str) -> String {
    minisign::sign(None, &keys.sk, Cursor::new(bytes), Some(comment), None)
        .unwrap()
        .to_string()
}

fn apk(version: &str) -> Vec<u8> {
    version.as_bytes().repeat(200_000)
}

/// What Android says about an APK.
fn app(version: &str, code: i64) -> App {
    App {
        package: "io.github.johannso.yappr".into(),
        version: version.into(),
        code,
        signers: vec!["ab".into()],
    }
}

fn old() -> App {
    app("1.4.0", 1_004_000)
}

fn new() -> App {
    app(NEW, 1_005_000)
}

struct Test {
    github: GitHub,
    dir: PathBuf,
    phone: Phone,
}

impl Test {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("yappr-updates-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let phone = Phone::open(&dir, "Pocket").unwrap();
        phone.change_settings(|s| s.setup_done = true);
        Self {
            github: GitHub::new(),
            dir,
            phone,
        }
    }

    /// The app is on the screen from the start.
    fn open(&self) -> Updates {
        self.phone.enter(Place::App);
        self.open_with(self.github.source())
    }

    fn open_with(&self, source: Source) -> Updates {
        Updates::open(&self.phone, "1.4.0", source).unwrap()
    }

    /// With [`NEW`] found.
    fn found(&self) -> Updates {
        let updates = self.open();
        becomes("it is found", || updates.view().offer.is_some());
        updates
    }

    fn files(&self) -> usize {
        fs::read_dir(self.dir.join("update")).map_or(0, |d| d.count())
    }

    fn saved(&self) -> Value {
        serde_json::from_slice(&fs::read(self.dir.join("update.json")).unwrap()).unwrap()
    }

    /// As if the last look had been long ago.
    fn time_passes(&self) {
        let mut saved = self.saved();
        saved["next"] = json!(1);
        fs::write(self.dir.join("update.json"), saved.to_string()).unwrap();
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Why it wasn't installed.
fn problem(updates: &Updates) -> Option<Problem> {
    let run = updates.begin().unwrap();
    assert_eq!(updates.get(run), None);
    assert_eq!(updates.view().step, None);
    updates.view().problem
}

#[test]
fn a_new_version_is_found_downloaded_and_handed_over() {
    let test = Test::new("whole");
    let apk = test.github.release(NEW);
    let updates = test.found();
    let offer = updates.view().offer.unwrap();
    assert_eq!(offer.version.to_string(), NEW);
    assert_eq!(offer.news, ["It flies.", "It sings."]);
    assert_eq!(offer.size, apk.len() as u64);
    // Nothing is downloaded without a tap.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(test.github.asked("/download"), 0);
    assert!(!updates.view().downloaded);

    let steps: Arc<Mutex<Vec<Step>>> = Arc::default();
    let (all, same) = (steps.clone(), updates.clone());
    test.phone.watch(move |event| {
        if *event == Event::Update {
            all.lock().unwrap().extend(same.view().step);
        }
    });
    let run = updates.begin().unwrap();
    assert_eq!(updates.begin(), None, "one tap is enough");
    let genuine = updates.get(run).unwrap();
    assert_eq!(fs::read(&genuine.file).unwrap(), apk);
    assert_eq!(genuine.sha256.len(), 64);
    // The percents only go up, and once all of it is here it is checked.
    let mut steps = steps.lock().unwrap().clone();
    // Finding it may still have been told then, which says one twice.
    steps.dedup();
    assert_eq!(steps.pop(), Some(Step::Checking));
    let percents = steps.iter().map(|step| match step {
        Step::Downloading { percent } => *percent,
        other => panic!("{other:?} during the download"),
    });
    assert!(percents.clone().count() > 5);
    assert!(percents.is_sorted_by(|a, b| a < b), "{steps:?}");
    assert_eq!(updates.view().step, Some(Step::Checking));
    assert!(updates.allow(run, &old(), Some(&new())));
    assert!(updates.quiet(run));
    assert_eq!(updates.view().step, Some(Step::Installing));

    // Android ended the old app, and this is the new one.
    let after = Updates::open(&test.phone, NEW, test.github.source()).unwrap();
    let view = after.view();
    assert_eq!(view.offer, None);
    assert_eq!(view.updated.unwrap().news, ["It flies.", "It sings."]);
    assert_eq!(test.files(), 0, "the file isn't needed any more");
    after.seen();
    assert_eq!(after.view().updated, None);
    let again = Updates::open(&test.phone, NEW, test.github.source()).unwrap();
    assert_eq!(again.view().updated, None);
}

#[test]
fn github_is_asked_once_a_day_and_told_nothing() {
    let test = Test::new("day");
    test.github.release(NEW);
    let updates = test.found();
    for _ in 0..5 {
        test.phone.leave(Place::App);
        test.phone.enter(Place::App);
    }
    let again = test.open();
    assert!(again.view().offer.is_some(), "it is remembered");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(test.github.asked("/releases"), 1);

    let request = test.github.change(|s| s.asked[0].to_lowercase());
    let names = request.lines().skip(1).filter_map(|l| l.split_once(':'));
    let mut names: Vec<_> = names.map(|(name, _)| name.to_owned()).collect();
    names.sort();
    assert_eq!(
        names,
        ["accept", "host", "user-agent", "x-github-api-version"]
    );
    assert!(request.contains("user-agent: yappr\r\n"));
    assert!(!request.contains("1.4.0") && !request.contains("pocket"));

    drop((updates, again));
    test.time_passes();
    let _next = test.open();
    becomes("the next day", || test.github.asked("/releases") == 2);
}

#[test]
fn it_only_looks_while_the_app_is_open_set_up_and_allowed() {
    let test = Test::new("when");
    test.github.release(NEW);
    let updates = test.open_with(test.github.source());
    test.phone.enter(Place::Keyboard);
    test.phone.enter(Place::Bubble);
    test.phone.change_settings(|s| s.setup_done = false);
    test.phone.enter(Place::App);
    test.phone.change_settings(|s| {
        s.setup_done = true;
        s.updates = false;
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(test.github.asked("/"), 0);

    test.phone.change_settings(|s| s.updates = true);
    becomes("it is found", || updates.view().offer.is_some());

    // Turned off, nothing of it is left.
    updates.get(updates.begin().unwrap()).unwrap();
    assert_eq!(test.files(), 2);
    test.phone.change_settings(|s| s.updates = false);
    let view = updates.view();
    assert_eq!((view.offer, view.step), (None, None));
    assert_eq!(test.files(), 0);
    assert_eq!(updates.begin(), None);
}

#[test]
fn only_finished_higher_and_signed_versions_count() {
    let test = Test::new("which");
    let assets = |version: &str| {
        let name = file_name(&version.parse().unwrap());
        [(name.clone(), 10), (format!("{name}.minisig"), 10)]
    };
    let list = |tag: &str, more: Value| {
        let version = tag.trim_start_matches('v');
        test.github.list(tag, &assets(version), more);
    };
    list("v1.3.9", json!({}));
    list("v1.4.0", json!({}));
    list("v1.4.10", json!({}));
    list("v1.4.9", json!({}));
    list("v2.0.0", json!({ "draft": true }));
    list("v2.0.1", json!({ "prerelease": true }));
    list("v2.0.2-beta.1", json!({}));
    // From before they were signed.
    test.github.list("v2.0.3", &assets("2.0.3")[..1], json!({}));
    // The APK comes later than the rest.
    let desktop = [("yappr-2.0.4-x86_64-linux.tar.gz".to_owned(), 10)];
    test.github
        .list("v2.0.4", &desktop, json!({ "body": null }));
    test.github.list("v0.3", &[], json!({}));
    let version = test.found().view().offer.unwrap().version;
    assert_eq!(version.to_string(), "1.4.10");
}

#[test]
fn nothing_newer_is_nothing_to_say() {
    let test = Test::new("nothing");
    test.github.release("1.4.0");
    let updates = test.open();
    becomes("it was asked", || test.github.asked("/releases") == 1);
    std::thread::sleep(Duration::from_millis(100));
    let view = updates.view();
    assert_eq!((view.offer, view.problem, view.updated), (None, None, None));
    assert_eq!(updates.begin(), None);
}

#[test]
fn github_can_have_enough() {
    let test = Test::new("limit");
    test.github.release(NEW);
    let updates = test.found();
    drop(updates);
    test.github.change(|s| s.status = Some(403));
    test.time_passes();
    let updates = test.open();
    becomes("it was asked", || test.github.asked("/releases") == 2);
    std::thread::sleep(Duration::from_millis(100));
    // What was found before is still true, and nobody is bothered.
    let view = updates.view();
    assert!(view.offer.is_some() && view.problem.is_none());
    // It isn't asked again soon.
    let _again = test.open();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(test.github.asked("/releases"), 2);
}

#[test]
fn without_a_network_it_tries_again_in_an_hour() {
    let nobody = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    // Nobody answers there, or not even the name is found.
    for address in [format!("http://{nobody}"), "http://github.invalid".into()] {
        let test = Test::new("offline");
        let key = test.github.keys.pk.to_box().unwrap().to_string();
        let source = Source::pretended(&address, &key, None).unwrap();
        test.phone.enter(Place::App);
        let updates = test.open_with(source);
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
        let wait = || test.saved()["next"].as_u64().unwrap().saturating_sub(now) / 60_000;
        becomes(&address, || wait() <= 61);
        assert!(wait() >= 59);
        assert_eq!(updates.view().problem, None);
    }
}

#[test]
fn a_broken_download_says_so_and_works_the_next_time() {
    let test = Test::new("broken");
    test.github.release(NEW);
    let updates = test.found();
    test.github.change(|s| s.cut = true);
    assert_eq!(problem(&updates), Some(Problem::Offline));
    assert_eq!(test.files(), 0);
    let run = updates.begin().unwrap();
    assert_eq!(updates.view().problem, None);
    assert!(updates.get(run).is_some());
}

#[test]
fn a_file_with_an_end_missing_is_damaged() {
    let test = Test::new("short");
    let apk = test.github.release(NEW);
    let updates = test.found();
    let name = file_name(&NEW.parse().unwrap());
    test.github.put(NEW, &name, &apk[..apk.len() / 2]);
    assert_eq!(problem(&updates), Some(Problem::Damaged));
    let longer = [apk.as_slice(), b"more"].concat();
    test.github.put(NEW, &name, &longer);
    assert_eq!(problem(&updates), Some(Problem::Damaged));
    assert_eq!(test.files(), 0);
}

#[test]
fn only_what_the_project_signed_for_this_version_counts() {
    let test = Test::new("signature");
    let apk = apk(NEW);
    let comment = trusted_comment(&NEW.parse().unwrap());
    let ours = sign(&test.github.keys, &apk, &comment);
    test.github.release_as(NEW, &apk, &ours);
    let updates = test.found();
    let name = file_name(&NEW.parse().unwrap());
    let signed = format!("{name}.minisig");

    let theirs = sign(&keys(), &apk, &comment);
    test.github.put(NEW, &signed, theirs.as_bytes());
    assert_eq!(problem(&updates), Some(Problem::NotGenuine));
    // An older one of ours, passed off as new.
    let older = sign(&test.github.keys, &apk, "yappr 1.4.0 android");
    test.github.put(NEW, &signed, older.as_bytes());
    assert_eq!(problem(&updates), Some(Problem::NotGenuine));
    let desktop = sign(&test.github.keys, &apk, "yappr 1.5.0 x86_64-linux");
    test.github.put(NEW, &signed, desktop.as_bytes());
    assert_eq!(problem(&updates), Some(Problem::NotGenuine));
    test.github.put(NEW, &signed, b"nonsense");
    assert_eq!(problem(&updates), Some(Problem::NotGenuine));
    // The right size, but something else inside.
    let mut other = apk.clone();
    other[1000] ^= 1;
    test.github.put(NEW, &signed, ours.as_bytes());
    test.github.put(NEW, &name, &other);
    assert_eq!(problem(&updates), Some(Problem::NotGenuine));
    assert_eq!(test.files(), 0);

    test.github.put(NEW, &name, &apk);
    assert!(updates.get(updates.begin().unwrap()).is_some());
}

#[test]
fn a_version_that_was_taken_back_is_gone() {
    let test = Test::new("gone");
    test.github.release(NEW);
    let updates = test.found();
    test.github.change(|s| s.files.clear());
    assert_eq!(problem(&updates), Some(Problem::Gone));
}

#[test]
fn it_asks_for_space_before_it_downloads() {
    let test = Test::new("space");
    test.github.release(NEW);
    test.phone.enter(Place::App);
    let updates = test.open_with(test.github.source_with(Some(|_| 1_000_000)));
    becomes("it is found", || updates.view().offer.is_some());
    assert_eq!(problem(&updates), Some(Problem::Space));
    assert_eq!(test.github.asked(".apk HTTP"), 0);
}

#[test]
fn cancelling_stops_the_download() {
    let test = Test::new("cancel");
    test.github.release(NEW);
    test.github.change(|s| s.slow = 100);
    let updates = test.found();
    let run = updates.begin().unwrap();
    let same = updates.clone();
    let getting = std::thread::spawn(move || same.get(run));
    becomes(
        "it has begun",
        || matches!(updates.view().step, Some(Step::Downloading { percent }) if percent > 5),
    );
    updates.cancel();
    let View { step, problem, .. } = updates.view();
    assert_eq!((step, problem), (None, None));
    assert_eq!(getting.join().unwrap(), None);
    assert!(!updates.allow(run, &old(), Some(&new())));
    assert!(!updates.quiet(run));
    assert_eq!(test.files(), 0);
    // The one before can't disturb the next one.
    test.github.change(|s| s.slow = 0);
    let next = updates.begin().unwrap();
    updates.ended(run, Outcome::Problem(Problem::Android));
    assert!(updates.get(next).is_some());
}

#[test]
fn android_only_gets_the_same_app_from_the_same_people() {
    let test = Test::new("same");
    test.github.release(NEW);
    let updates = test.found();
    let refused = |file: Option<App>| {
        let run = updates.begin().unwrap();
        updates.get(run).unwrap();
        assert!(!updates.allow(run, &old(), file.as_ref()));
        assert!(!updates.quiet(run));
        assert_eq!(test.files(), 0);
        updates.view().problem.unwrap()
    };
    assert_eq!(refused(None), Problem::TooOld);
    let package = "io.github.johannso.yappr2".into();
    assert_eq!(refused(Some(App { package, ..new() })), Problem::WrongApp);
    // A lower or the same number, whatever it calls itself.
    assert_eq!(refused(Some(app(NEW, 1_003_000))), Problem::WrongApp);
    assert_eq!(refused(Some(app(NEW, 1_004_000))), Problem::WrongApp);
    assert_eq!(refused(Some(app("1.3.0", 1_005_000))), Problem::WrongApp);
    for signers in [vec![], vec!["cd".into()], vec!["ab".into(), "cd".into()]] {
        assert_eq!(refused(Some(App { signers, ..new() })), Problem::OtherKey);
    }
}

#[test]
fn a_no_keeps_the_file_for_another_time() {
    let test = Test::new("no");
    test.github.release(NEW);
    let updates = test.found();
    let run = updates.begin().unwrap();
    updates.get(run).unwrap();
    assert!(updates.allow(run, &old(), Some(&new())) && updates.quiet(run));
    updates.ended(run, Outcome::from_android(3, -1));
    let view = updates.view();
    assert_eq!(
        (view.step, view.problem, view.downloaded),
        (None, None, true)
    );

    // Also after the app was closed. It is checked again, not downloaded.
    let next = test.open();
    assert!(next.view().downloaded);
    let genuine = next.get(next.begin().unwrap()).unwrap();
    assert_eq!(test.github.asked(".apk HTTP"), 1);
    next.cancel();

    // Whoever changed it meanwhile gains nothing.
    let mut bytes = fs::read(&genuine.file).unwrap();
    bytes[5] ^= 1;
    fs::write(&genuine.file, bytes).unwrap();
    let genuine = next.get(next.begin().unwrap()).unwrap();
    assert_eq!(fs::read(genuine.file).unwrap(), apk(NEW));
    assert_eq!(test.github.asked(".apk HTTP"), 2);
}

#[test]
fn a_dictation_is_never_interrupted() {
    let test = Test::new("dictating");
    test.github.release(NEW);
    let desk = Computer::new(&test.dir, "desk", "hello", 700, 0);
    test.phone.pair(&desk.code(desk.port())).unwrap();
    let updates = test.found();
    becomes("it is connected", || {
        test.phone.snapshot().computers[0].link == State::Connected
    });
    let texts = Arc::new(AtomicU32::new(0));
    let heard = texts.clone();
    test.phone.watch(move |event| {
        if matches!(event, Event::Text { .. }) {
            heard.fetch_add(1, Ordering::Relaxed);
        }
    });
    let id = test.phone.start(Place::Bubble, To::Phone, false).unwrap();
    let run = updates.begin().unwrap();
    updates.get(run).unwrap();
    assert!(updates.allow(run, &old(), Some(&new())));
    let same = updates.clone();
    let waiting = std::thread::spawn(move || same.quiet(run));
    becomes("it waits", || updates.view().step == Some(Step::Waiting));
    test.phone.audio(id, &vec![1; 64_000]);
    test.phone.stop(id);
    becomes("there is a text", || texts.load(Ordering::Relaxed) == 1);
    // It isn't at the cursor yet.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(updates.view().step, Some(Step::Waiting));
    assert!(!waiting.is_finished());
    test.phone.typed(id);
    assert!(waiting.join().unwrap());
}

#[test]
fn nothing_opens_in_front_of_another_app() {
    let test = Test::new("away");
    test.github.release(NEW);
    let updates = test.found();
    let run = updates.begin().unwrap();
    updates.get(run).unwrap();
    test.phone.leave(Place::App);
    assert!(!updates.quiet(run));
    let view = updates.view();
    assert_eq!(
        (view.step, view.problem, view.downloaded),
        (None, None, true)
    );
}

#[test]
fn later_lasts_until_the_next_version() {
    let test = Test::new("later");
    test.github.release(NEW);
    let updates = test.found();
    updates.later();
    assert!(updates.view().later && updates.view().offer.is_some());
    drop(updates);
    test.github.release("1.6.0");
    test.time_passes();
    let updates = test.open();
    assert!(updates.view().later, "it is remembered");
    becomes("the next one is found", || !updates.view().later);
    assert_eq!(updates.view().offer.unwrap().version.to_string(), "1.6.0");
}

#[test]
fn what_android_says_has_words() {
    let says = |status, verification| Outcome::from_android(status, verification);
    assert_eq!(says(3, -1), Outcome::Declined);
    assert_eq!(says(6, -1), Outcome::Problem(Problem::Space));
    assert_eq!(says(5, -1), Outcome::Problem(Problem::OtherKey));
    assert_eq!(says(1, -1), Outcome::Problem(Problem::Android));
    // Android aborts by itself if it can't check who made an app.
    assert_eq!(says(3, 0), Outcome::Problem(Problem::Unverified));
    assert_eq!(says(3, 1), Outcome::Problem(Problem::Offline));
    assert_eq!(says(3, 2), Outcome::Problem(Problem::Blocked));
}
