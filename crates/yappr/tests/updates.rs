//! Updating from a pretended GitHub, with a key made for each test.
#![cfg(debug_assertions)]

mod common;

use common::{Computer, free_port, pretend, until, wait};
use minisign::KeyPair;
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Cursor, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const NEW: &str = "1.1.0";
const BROKEN: &str = "#!/bin/sh\n[ \"$1\" = --version ] && echo yappr 1.1.0 && exit\n";

struct GitHub {
    port: u16,
    keys: KeyPair,
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// Ends the next download halfway.
    cut: Arc<Mutex<bool>>,
}

fn answer(
    mut stream: TcpStream,
    files: &Mutex<HashMap<String, Vec<u8>>>,
    cut: &Mutex<bool>,
) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let path = line.split(' ').nth(1)?.to_owned();
    let mut from = 0;
    loop {
        line.clear();
        reader.read_line(&mut line).ok()?;
        if let Some(range) = line.to_lowercase().strip_prefix("range: bytes=") {
            from = range.trim().trim_end_matches('-').parse().ok()?;
        }
        if line.trim().is_empty() {
            break;
        }
    }
    let body = files.lock().unwrap().get(&path).cloned();
    let Some(body) = body else {
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
            .ok()?;
        return None;
    };
    let rest = &body[from..];
    let status = if from > 0 {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        rest.len()
    )
    .ok()?;
    let archive = path.ends_with(".tar.gz");
    let end = if archive && std::mem::take(&mut *cut.lock().unwrap()) {
        rest.len() / 2
    } else {
        rest.len()
    };
    stream.write_all(&rest[..end]).ok()
}

impl GitHub {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let github = Self {
            port: listener.local_addr().unwrap().port(),
            keys: KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap(),
            files: Arc::default(),
            cut: Arc::default(),
        };
        let (files, cut) = (github.files.clone(), github.cut.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (files, cut) = (files.clone(), cut.clone());
                std::thread::spawn(move || answer(stream.unwrap(), &files, &cut));
            }
        });
        github
    }

    fn put(&self, path: &str, body: impl Into<Vec<u8>>) {
        let path = path.to_owned();
        self.files.lock().unwrap().insert(path, body.into());
    }

    fn sign(&self, keys: &KeyPair, bytes: &[u8], comment: &str) -> String {
        minisign::sign(None, &keys.sk, Cursor::new(bytes), Some(comment), None)
            .unwrap()
            .to_string()
    }

    /// Releases a version made of one script.
    fn release(&self, version: &str, program: &str) {
        let archive = archive(version, program);
        let comment = format!("yappr {version} x86_64-linux");
        let signature = self.sign(&self.keys, &archive, &comment);
        self.release_as(version, &archive, &signature, archive.len() as u64);
    }

    fn release_as(&self, version: &str, archive: &[u8], signature: &str, size: u64) {
        let name = format!("yappr-{version}-x86_64-linux.tar.gz");
        let asset = |name: &str, size: u64| {
            serde_json::json!({
                "name": name,
                "size": size,
                "browser_download_url": format!("http://127.0.0.1:{}/files/{name}", self.port),
            })
        };
        let release = serde_json::json!({
            "tag_name": format!("v{version}"),
            "assets": [
                asset(&name, size),
                asset(&format!("{name}.minisig"), signature.len() as u64),
            ],
        });
        self.put(&format!("/files/{name}"), archive);
        self.put(&format!("/files/{name}.minisig"), signature);
        self.put("/releases/latest", release.to_string());
        self.put(&format!("/releases/tags/v{version}"), release.to_string());
    }

    /// A computer with version 1.0.0 that looks here for new ones.
    fn computer(&self, name: &str) -> Computer {
        let mut computer = Computer::new(name).with_model();
        computer.install("1.0.0");
        computer.set("YAPPR_TEST_UPDATE_KEY", self.keys.pk.to_base64());
        computer.set(
            "YAPPR_TEST_RELEASES",
            format!("http://127.0.0.1:{}/releases", self.port),
        );
        computer.set("YAPPR_TEST_CHECK_SECONDS", "0.2");
        computer.set("YAPPR_TEST_COUNTDOWN_SECONDS", "1");
        computer.set("YAPPR_TRIAL_SECONDS", "20");
        computer
    }
}

fn archive(version: &str, program: &str) -> Vec<u8> {
    let zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(zip);
    let mut header = tar::Header::new_gnu();
    header.set_size(program.len() as u64);
    header.set_mode(0o755);
    let path = format!("yappr-{version}/yappr");
    tar.append_data(&mut header, path, program.as_bytes())
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap()
}

/// While a new version starts, nobody answers for a moment.
#[track_caller]
fn until_says(computer: &Computer, words: &str) {
    let mut last = String::new();
    let what = format!("“{words}” on {}", computer.name);
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        until(&what, 30., || {
            let out = computer.try_run(&["status"]);
            last = String::from_utf8_lossy(&out.stdout).into_owned();
            last.contains(words).then_some(())
        });
    }));
    assert!(found.is_ok(), "{what}, but: {last}\n{}", computer.log());
}

fn versions(computer: &Computer) -> Vec<String> {
    let folder = computer.paths().data.join("app/versions");
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn current(computer: &Computer) -> PathBuf {
    fs::read_link(computer.paths().data.join("app/current")).unwrap()
}

/// Two computers with version 1.0.0, the second using the first.
fn pair(github: &GitHub) -> (Computer, Computer) {
    let mut desktop = github.computer("desktop");
    desktop.change_settings(&format!(
        "[computers]\nshare = true\nport = {}",
        free_port()
    ));
    desktop.start();
    let mut laptop = github.computer("laptop");
    laptop.start();
    let code = desktop.run(&["pair"]);
    laptop.run(&["pair", code.lines().next().unwrap()]);
    laptop.until_status("Transcribes on desktop (connected)");
    (desktop, laptop)
}

#[test]
fn one_click_updates_both_computers() {
    let github = GitHub::new();
    let (desktop, laptop) = pair(&github);
    laptop.dictate(0.6);
    laptop.until_typed("Words from desktop.");
    github.release(NEW, &pretend(NEW));
    until_says(&laptop, "Yappr 1.1.0 is ready");
    assert!(laptop.run(&["update"]).contains(NEW));
    until_says(&laptop, "Updating desktop");
    until_says(&laptop, "Restarts in");
    // The other computer is done before this one starts.
    until_says(&desktop, "Yappr 1.1.0: ready");
    until_says(&laptop, "Updated to Yappr 1.1.0");
    laptop.until_status("Transcribes on desktop (connected)");

    assert_eq!(laptop.history().len(), 1);
    laptop.dictate(0.6);
    laptop.until_typed("Words from desktop. Words from desktop.");
    for computer in [&desktop, &laptop] {
        assert_eq!(current(computer), PathBuf::from("versions/1.1.0"));
        assert_eq!(versions(computer), ["1.0.0", "1.1.0"]);
        let app = computer.paths().data.join("app");
        for left in ["trial", "trying", "failed", "backup", "downloads"] {
            assert!(!app.join(left).exists(), "{left}");
        }
    }
}

#[test]
fn only_the_right_signature_will_do() {
    let github = GitHub::new();
    let good = archive(NEW, &pretend(NEW));
    let comment = "yappr 1.1.0 x86_64-linux";
    let stranger = KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let mut changed = good.clone();
    *changed.last_mut().unwrap() ^= 1;
    let mine = github.sign(&github.keys, &good, comment);
    let cases = [
        (
            "a stranger's",
            &good,
            github.sign(&stranger, &good, comment),
        ),
        ("a changed file", &changed, mine.clone()),
        (
            "an old version's",
            &good,
            github.sign(&github.keys, &good, "yappr 1.0.5 x86_64-linux"),
        ),
        (
            "a changed comment",
            &good,
            github
                .sign(&github.keys, &good, "yappr 1.0.5 x86_64-linux")
                .replace("yappr 1.0.5", "yappr 1.1.0"),
        ),
        ("none", &good, String::new()),
    ];
    std::thread::scope(|scope| {
        for (what, archive, signature) in cases {
            let mut computer = github.computer("laptop");
            let github = &github;
            // One release each, on a server of its own.
            let own = GitHub {
                keys: github.keys.clone(),
                ..GitHub::new()
            };
            own.release_as(NEW, archive, &signature, archive.len() as u64);
            computer.set(
                "YAPPR_TEST_RELEASES",
                format!("http://127.0.0.1:{}/releases", own.port),
            );
            scope.spawn(move || {
                computer.start();
                until_says(&computer, "failed on laptop (NotGenuine)");
                assert_eq!(versions(&computer), ["1.0.0"], "{what}");
                computer.dictate(0.6);
                computer.until_typed("Words from laptop.");
                computer.run(&["quit"]);
                assert!(computer.wait_for_exit());
                drop(own);
            });
        }
    });
}

#[test]
fn a_broken_connection_is_picked_up_again() {
    let github = GitHub::new();
    *github.cut.lock().unwrap() = true;
    github.release(NEW, &pretend(NEW));
    let mut laptop = github.computer("laptop");
    laptop.start();
    until_says(&laptop, "Yappr 1.1.0 is ready");
    assert!(laptop.log().contains("interrupted"));
}

#[test]
fn a_full_disk_is_explained() {
    let github = GitHub::new();
    let archive = archive(NEW, &pretend(NEW));
    let signature = github.sign(&github.keys, &archive, "yappr 1.1.0 x86_64-linux");
    github.release_as(NEW, &archive, &signature, 1 << 50);
    let mut laptop = github.computer("laptop");
    laptop.start();
    until_says(&laptop, "failed on laptop (DiskFull)");
    // There is space again.
    github.release(NEW, &pretend(NEW));
    laptop.run(&["update"]);
    until_says(&laptop, "Updated to Yappr 1.1.0");
}

/// Ruins everything it can reach, then ends or hangs.
fn vandal(end: &str) -> String {
    format!(
        "{BROKEN}echo nonsense > \"$XDG_DATA_HOME/yappr/yappr.db\"\n\
         echo nonsense > \"$XDG_CONFIG_HOME/yappr/settings.toml\"\n{end}\n"
    )
}

#[test]
fn a_version_that_does_not_start_is_undone() {
    std::thread::scope(|scope| {
        for (end, seconds) in [("exit 1", "20"), ("sleep 100", "6")] {
            scope.spawn(move || {
                let github = GitHub::new();
                github.release(NEW, &vandal(end));
                let mut laptop = github.computer("laptop");
                laptop.set("YAPPR_TRIAL_SECONDS", seconds);
                laptop.start();
                laptop.dictate(0.6);
                laptop.until_typed("Words from laptop.");
                let settings = fs::read(laptop.paths().settings()).unwrap();
                until_says(&laptop, "is ready");
                laptop.run(&["update"]);
                until_says(&laptop, "failed on laptop (DidntStart)");
                until_says(&laptop, "Yappr 1.0.0: ready");
                assert_eq!(laptop.history().len(), 1);
                assert_eq!(fs::read(laptop.paths().settings()).unwrap(), settings);
                assert_eq!(versions(&laptop), ["1.0.0"]);

                // It isn't tried again and again, but a click works.
                wait(1.);
                assert!(!laptop.run(&["status"]).contains("is ready"));
                github.release(NEW, &pretend(NEW));
                laptop.run(&["update"]);
                until_says(&laptop, "Updated to Yappr 1.1.0");
                assert_eq!(laptop.history().len(), 1);
            });
        }
    });
}

#[test]
fn a_power_cut_during_the_trial_is_undone() {
    let github = GitHub::new();
    github.release(NEW, &vandal("touch \"$XDG_STATE_HOME/started\"; sleep 100"));
    let mut laptop = github.computer("laptop");
    laptop.start();
    laptop.dictate(0.6);
    laptop.until_typed("Words from laptop.");
    until_says(&laptop, "is ready");
    laptop.run(&["update"]);
    let sign = laptop.root.join("state/started");
    until("the trial", 20., || sign.exists().then_some(()));
    laptop.kill();
    laptop.start();
    until_says(&laptop, "Yappr 1.0.0: ready");
    until_says(&laptop, "failed on laptop (DidntStart)");
    assert_eq!(laptop.history().len(), 1);
}

#[test]
fn quitting_during_the_trial_is_not_a_failure() {
    let github = GitHub::new();
    github.release(NEW, &pretend(NEW));
    let mut laptop = github.computer("laptop");
    laptop.start();
    until_says(&laptop, "is ready");
    laptop.run(&["update"]);
    until_says(&laptop, "Yappr 1.1.0");
    let app = laptop.paths().data.join("app");
    assert!(app.join("trying").exists());
    laptop.run(&["quit"]);
    assert!(laptop.wait_for_exit());
    assert!(app.join("trial").exists() && !app.join("trying").exists());
    assert_eq!(current(&laptop), PathBuf::from("versions/1.0.0"));
    laptop.start();
    until_says(&laptop, "Yappr 1.1.0: ready");
    until("the end of the trial", 20., || {
        (current(&laptop) == Path::new("versions/1.1.0")).then_some(())
    });
}

#[test]
fn nobody_gets_in_the_way_of_a_trial() {
    let github = GitHub::new();
    // Slow to start, so everyone else would be faster.
    let slow = pretend(NEW).replacen('\n', "\nsleep 2\n", 1);
    github.release(NEW, &slow);
    let mut laptop = github.computer("laptop");
    laptop.start();
    laptop.dictate(0.6);
    laptop.until_typed("Words from laptop.");
    until_says(&laptop, "is ready");
    laptop.run(&["update"]);
    let trying = laptop.paths().data.join("app/trying");
    until("the trial", 20., || trying.exists().then_some(()));
    // The app's icon, and a command that starts Yappr if it isn't running.
    std::thread::scope(|scope| {
        let icon = scope.spawn(|| laptop.try_run(&["--background"]));
        let command = scope.spawn(|| laptop.try_run(&["serve"]));
        assert!(icon.join().unwrap().status.success());
        assert!(command.join().unwrap().status.success());
    });
    assert_eq!(current(&laptop), PathBuf::from("versions/1.1.0"));
    until_says(&laptop, "Yappr 1.1.0: ready");
    assert_eq!(laptop.history().len(), 1);
}

#[test]
fn a_computer_that_was_off_catches_up() {
    let github = GitHub::new();
    let (mut desktop, laptop) = pair(&github);
    desktop.kill();
    laptop.until_status("(off)");
    github.release(NEW, &pretend(NEW));
    until_says(&laptop, "is ready");
    laptop.run(&["update"]);
    until_says(&laptop, "Updated to Yappr 1.1.0");
    // It doesn't look for updates by itself in this test.
    desktop.set("YAPPR_TEST_CHECK_SECONDS", "1000");
    desktop.start();
    until_says(&desktop, "Yappr 1.1.0: ready");
}

#[test]
fn one_failure_does_not_stop_the_other_computer() {
    let github = GitHub::new();
    let (desktop, laptop) = pair(&github);
    // Something is in the way on the desktop.
    let folder = desktop.paths().data.join("app/versions");
    let blocked = folder.join(".unpacking");
    fs::write(&blocked, "").unwrap();
    github.release(NEW, &pretend(NEW));
    until_says(&laptop, "is ready");
    laptop.run(&["update"]);
    until_says(&laptop, "Yappr 1.1.0: ready");
    until_says(&laptop, "failed on desktop");
    assert!(desktop.run(&["status"]).contains("Yappr 1.0.0"));

    fs::remove_file(&blocked).unwrap();
    laptop.run(&["update"]);
    until_says(&laptop, "Updated to Yappr 1.1.0");
    until_says(&desktop, "Yappr 1.1.0: ready");
}

#[test]
fn a_dictation_is_never_interrupted() {
    let github = GitHub::new();
    let (desktop, laptop) = pair(&github);
    github.release(NEW, &pretend(NEW));
    until_says(&laptop, "is ready");
    laptop.run(&["start"]);
    laptop.until_status("recording");
    laptop.run(&["update"]);
    wait(3.);
    for computer in [&desktop, &laptop] {
        assert!(computer.run(&["status"]).contains("Yappr 1.0.0"));
    }
    laptop.run(&["stop"]);
    laptop.until_typed("Words from desktop.");
    until_says(&laptop, "Updated to Yappr 1.1.0");
    until_says(&desktop, "Yappr 1.1.0: ready");
    assert_eq!(laptop.typed(), "Words from desktop.");
    assert_eq!(laptop.history().len(), 1);
}

#[test]
fn an_ignored_update_happens_when_nobody_dictates() {
    let github = GitHub::new();
    github.release(NEW, &pretend(NEW));
    let mut laptop = github.computer("laptop");
    laptop.set("YAPPR_TEST_IDLE_SECONDS", "3");
    laptop.start();
    laptop.run(&["start"]);
    wait(4.);
    assert!(laptop.run(&["status"]).contains("Yappr 1.0.0: recording"));
    laptop.run(&["stop"]);
    until_says(&laptop, "Yappr 1.1.0: ready");
    assert_eq!(laptop.typed(), "Words from laptop.");
}

#[test]
fn it_stays_off_without_a_key_or_from_a_package() {
    let github = GitHub::new();
    github.release(NEW, &pretend(NEW));
    let mut without_key = github.computer("laptop");
    without_key.set("YAPPR_TEST_UPDATE_KEY", "# none yet");
    let mut from_a_package = Computer::new("other");
    for computer in [&mut without_key, &mut from_a_package] {
        computer.start();
        wait(0.5);
        let refused = computer.refuse(&["update"]);
        assert!(refused.contains("doesn't update itself"), "{refused}");
    }
}
