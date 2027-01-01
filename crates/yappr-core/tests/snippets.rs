//! Snippets through the running app, for the ways that need its window. The
//! others are in `crates/yappr/tests`.

use std::{
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use yappr_core::{
    app::{App, Do, Parts},
    handy::Places,
    insert::{Inserter, Outcome, Way},
    media::Bus,
    net::identity::about_this_computer,
    paths::Paths,
    recorder::FileMicrophone,
    worker::fake::Fixed,
};

/// Writes down each text, and whether it came as a snippet.
#[derive(Clone, Default)]
struct Paper(Arc<Mutex<Vec<(String, bool)>>>);

impl Inserter for Paper {
    fn insert(&mut self, text: &str, way: &Way) -> Outcome {
        let line = (text.to_owned(), way.snippet);
        self.0.lock().unwrap().push(line);
        Outcome::Inserted
    }
}

#[track_caller]
fn until(what: &str, mut check: impl FnMut() -> bool) {
    let started = Instant::now();
    while !check() {
        assert!(started.elapsed().as_secs() < 20, "waited for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn trying_again_finds_a_snippet_too() {
    // Starting the app looks for an old autostart entry, so this has to run
    // where the real one can't be found.
    const FOLDER: &str = "YAPPR_TEST_SNIPPETS_FOLDER";
    let Some(folder) = std::env::var_os(FOLDER) else {
        let folder = std::env::temp_dir().join(format!("yappr-snippets-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .env_clear()
            .env("PATH", &folder)
            .env("HOME", &folder)
            .env(FOLDER, &folder)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{said}");
        return;
    };
    const ADDRESS: &str = "1 Main Street\nSpringfield";
    let speech = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/speech/jfk.wav");
    let paths = Paths::under(std::path::Path::new(&folder));
    paths.create().unwrap();
    std::fs::write(paths.settings(), "model = \"whisper-tiny.en\"\n").unwrap();
    let paper = Paper::default();
    let app = App::start(Parts {
        about: about_this_computer(),
        paths,
        microphone: Box::new(FileMicrophone::new(speech.into())),
        inserter: Box::new(paper.clone()),
        players: Box::new(Bus::default()),
        engine: Some(Box::new(Fixed::new("My address. ", Duration::ZERO))),
        model_host: "http://127.0.0.1:9".into(),
        updater: None,
        handy: Places::from_env(),
    })
    .unwrap();
    let failed = || app.history(|h| h.add_failed(1, &[0.1; 16_000], "it didn’t work").unwrap());
    let written = |entry| app.history(|h| h.get(entry).unwrap().unwrap().text);
    let snippet = |name: &'static str| {
        app.change(move |s| {
            s.vocabulary.snippets.clear();
            s.vocabulary.keep_snippet(None, name, ADDRESS).unwrap();
        });
    };

    // In the history. Nothing goes to the cursor.
    snippet("my address");
    let entry = failed();
    app.act(Do::Retry { entry, here: false });
    until("the history", || written(entry).as_deref() == Some(ADDRESS));
    assert!(paper.0.lock().unwrap().is_empty());

    // At the cursor.
    let entry = failed();
    app.act(Do::RetryAndInsert { entry });
    until("the text", || paper.0.lock().unwrap().len() == 1);
    assert_eq!(written(entry).as_deref(), Some(ADDRESS));

    snippet("another address");
    let entry = failed();
    app.act(Do::RetryAndInsert { entry });
    until("the words", || paper.0.lock().unwrap().len() == 2);
    let expected = [(ADDRESS.into(), true), ("My address. ".into(), false)];
    assert_eq!(*paper.0.lock().unwrap(), expected);
    app.act(Do::Quit);
}
