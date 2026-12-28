use super::*;
use crate::paths::testing::Temp;
use serde_json::json;
use std::{collections::BTreeMap, os::unix::fs::symlink, time::SystemTime};

/// Some contents of its own for every name.
fn contents(name: &str, size: usize) -> Vec<u8> {
    name.bytes().cycle().take(size).collect()
}

fn file(name: &str, size: usize) -> serde_json::Value {
    json!({
        "filename": name,
        "size": size,
        "sha256": hex(&Sha256::digest(contents(name, size))),
    })
}

fn model(id: &str, role: &str, files: serde_json::Value) -> serde_json::Value {
    json!({
        "id": id, "name": id, "repository": format!("handy-computer/{id}-gguf"),
        "revision": "abc", "license": "mit", "family": "whisper", "languages": ["en"],
        "capabilities": {}, "quant": "Q8_0", "role": role, "files": files,
    })
}

const MB: usize = 1 << 20;

/// A short list of small models.
fn catalog() -> &'static Catalog {
    let catalog = json!({
        "methodology": {
            "dictationSeconds": 1., "speedTradeErrorShare": 1., "errorOffsetPercent": 1.,
            "instantWaitSeconds": 1., "worstLanguageWeight": 1., "overallMaxWaitSeconds": 1.,
            "maxLanguageErrorPercent": 1.,
        },
        "languageDetector": "detector",
        "results": {},
        "models": [
            model("small", "asr", json!({
                "Q8_0": file("small-Q8_0.gguf", 3 * MB + 5),
                "Q5_K_M": file("small-Q5_K_M.gguf", 2 * MB),
            })),
            model("large", "asr", json!({ "Q8_0": file("large-Q8_0.gguf", 5 * MB) })),
            // As large as another one.
            model("twin", "asr", json!({ "Q8_0": file("twin-Q8_0.gguf", 5 * MB) })),
            model("detector", "langid", json!({ "Q8_0": file("detector-Q8_0.gguf", MB) })),
            model("diarizer", "diarize", json!({ "Q8_0": file("who-Q8_0.gguf", 7 * MB) })),
        ],
    });
    Box::leak(Box::new(serde_json::from_value(catalog).unwrap()))
}

/// A computer that Handy was used on.
struct Pretended {
    temp: Temp,
    places: Places,
    store: Store,
}

impl Pretended {
    fn new() -> Self {
        let temp = Temp::new();
        let places = Places {
            data: vec![temp.0.join("nowhere"), temp.0.join(FOLDER)],
            caches: vec![temp.0.join("hub")],
        };
        fs::create_dir_all(temp.0.join(FOLDER).join("models")).unwrap();
        let store = Store::new(temp.paths().models(), "");
        Self {
            temp,
            places,
            store,
        }
    }

    fn settings(&self, text: &str) {
        fs::write(self.temp.0.join(FOLDER).join(SETTINGS), text).unwrap();
    }

    fn in_models(&self, name: &str, bytes: &[u8]) {
        fs::write(self.temp.0.join(FOLDER).join("models").join(name), bytes).unwrap();
    }

    /// The way the Hugging Face cache keeps files.
    fn in_cache(&self, repository: &str, commit: &str, name: &str, bytes: &[u8]) {
        let folder = self.temp.0.join("hub").join(repository);
        let snapshot = folder.join("snapshots").join(commit);
        fs::create_dir_all(folder.join("blobs")).unwrap();
        fs::create_dir_all(&snapshot).unwrap();
        let blob = hex(&Sha256::digest(bytes));
        fs::write(folder.join("blobs").join(&blob), bytes).unwrap();
        symlink(format!("../../blobs/{blob}"), snapshot.join(name)).unwrap();
    }

    /// Everything of Handy's, with the times of the last change.
    fn handys_files(&self) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
        fn look(dir: &Path, found: &mut BTreeMap<PathBuf, (Vec<u8>, SystemTime)>) {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    look(&path, found);
                } else {
                    let changed = entry.metadata().unwrap().modified().unwrap();
                    found.insert(path.clone(), (fs::read(&path).unwrap(), changed));
                }
            }
        }
        let mut found = BTreeMap::new();
        look(&self.temp.0.join(FOLDER), &mut found);
        look(&self.temp.0.join("hub"), &mut found);
        found
    }

    fn take(&self) -> Outcome {
        let before = self.handys_files();
        let mut seen = Vec::new();
        let outcome = take_over(
            &self.places,
            catalog(),
            &self.store,
            true,
            Vec::new,
            &Stop::default(),
            &mut |percent| seen.push(percent),
        );
        assert!(seen.is_sorted() && seen.last() <= Some(&100), "{seen:?}");
        assert_eq!(self.handys_files(), before, "Handy's files are untouched");
        assert!(!unfinished(&self.store).exists());
        outcome.unwrap()
    }

    fn here(&self) -> Vec<String> {
        let files = fs::read_dir(self.store.dir()).unwrap().flatten();
        let mut names: Vec<_> = files
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

#[test]
fn models_come_from_the_folder_and_the_cache() {
    let handy = Pretended::new();
    let large = contents("large-Q8_0.gguf", 5 * MB);
    let small = contents("small-Q8_0.gguf", 3 * MB + 5);
    // Whatever the user called it: the contents decide.
    handy.in_models("my favourite.gguf", &large);
    let cache = "models--handy-computer--small-gguf";
    handy.in_cache(cache, "main", "small-Q8_0.gguf", &small);
    handy.in_cache(
        "models--handy-computer--detector-gguf",
        "main",
        "detector-Q8_0.gguf",
        &contents("detector-Q8_0.gguf", MB),
    );
    let report = handy.take().report;
    assert_eq!(report.models, ["large", "small"]);
    assert_eq!(report.left, [""; 0]);
    assert_eq!(report.taken(), ["Models: large and small"]);
    assert_eq!(
        handy.here(),
        ["detector-Q8_0.gguf", "large-Q8_0.gguf", "small-Q8_0.gguf"]
    );
    for (name, bytes) in [("large-Q8_0.gguf", &large), ("small-Q8_0.gguf", &small)] {
        let copy = handy.store.dir().join(name);
        assert_eq!(fs::read(&copy).unwrap(), *bytes);
        let meta = fs::symlink_metadata(&copy).unwrap();
        use std::os::unix::fs::MetadataExt;
        assert!(meta.is_file(), "no link into Handy's folder");
        assert_eq!((meta.nlink(), meta.mode() & 0o777), (1, 0o600));
    }
}

#[test]
fn a_model_that_is_already_here_is_left_alone() {
    let handy = Pretended::new();
    let bytes = contents("large-Q8_0.gguf", 5 * MB);
    handy.in_models("large-Q8_0.gguf", &bytes);
    let mine = handy.store.dir().join("large-Q8_0.gguf");
    // Different on purpose, to notice if it was replaced.
    fs::write(&mine, vec![7; 5 * MB]).unwrap();
    assert_eq!(
        handy.places.look(catalog(), &handy.store),
        Some(Found::default())
    );
    let report = handy.take().report;
    assert!(report.models.is_empty());
    assert_eq!(report.taken(), ["Already here: large"]);
    assert_eq!(fs::read(&mine).unwrap(), vec![7; 5 * MB]);
}

#[test]
fn a_wrong_checksum_is_refused_and_nothing_is_left() {
    let handy = Pretended::new();
    let mut bytes = contents("large-Q8_0.gguf", 5 * MB);
    bytes[4 * MB] ^= 1;
    handy.in_models("large-Q8_0.gguf", &bytes);
    let report = handy.take().report;
    assert!(report.models.is_empty());
    assert_eq!(report.left, ["large is damaged in Handy’s folder."]);
    assert!(handy.here().is_empty());

    // Unless there is a good one somewhere else.
    handy.in_cache(
        "models--handy-computer--large-gguf",
        "main",
        "large-Q8_0.gguf",
        &contents("large-Q8_0.gguf", 5 * MB),
    );
    let report = handy.take().report;
    assert_eq!(report.models, ["large"]);
    assert_eq!(report.left, [""; 0]);
}

#[test]
fn stopping_leaves_no_half_model_and_no_settings() {
    let handy = Pretended::new();
    handy.settings("{\"settings\": {\"custom_words\": [\"Yappr\"]}}");
    handy.in_models("large-Q8_0.gguf", &contents("large-Q8_0.gguf", 5 * MB));
    handy.in_models("small-Q8_0.gguf", &contents("small-Q8_0.gguf", 3 * MB + 5));
    let before = handy.handys_files();
    let take = |until: u32| {
        let stop = Stop::default();
        let devices = Vec::new;
        let outcome = take_over(
            &handy.places,
            catalog(),
            &handy.store,
            true,
            devices,
            &stop,
            &mut |percent| {
                if percent >= until {
                    stop.stop();
                }
            },
        );
        assert_eq!(outcome, None);
        assert!(!unfinished(&handy.store).exists());
    };
    take(20);
    assert!(handy.here().is_empty());
    // In the middle of the second one: the first is complete and stays.
    take(80);
    assert_eq!(handy.here(), ["large-Q8_0.gguf"]);
    assert_eq!(handy.handys_files(), before);
    assert_eq!(handy.take().report.models, ["small"]);
}

#[test]
fn models_in_other_formats_are_named() {
    let handy = Pretended::new();
    handy.in_models("ggml-large-v3-turbo.bin", b"x");
    handy.in_models("whisper_medical.bin", b"x");
    handy.in_models("bird songs.gguf", b"x");
    handy.in_models("large-Q8_0.gguf", b"an earlier version");
    handy.in_models("small-Q8_0.gguf.partial", b"x");
    handy.in_models(".hidden.gguf", b"x");
    handy.in_models("notes.txt", b"x");
    let old = handy
        .temp
        .0
        .join(FOLDER)
        .join("models/parakeet-tdt-0.6b-v3-int8");
    fs::create_dir(old).unwrap();
    // Somebody else's.
    handy.in_cache("models--someone--llama", "main", "llama.gguf", b"x");
    let report = handy.take().report;
    assert_eq!(
        report.left,
        [
            "Parakeet V3, Whisper Turbo and whisper_medical are in an old format that Yappr \
             can’t use. There are new ones in Models.",
            "bird songs and large aren’t models Yappr knows.",
        ]
    );
    assert!(handy.here().is_empty() && report.taken().is_empty());
}

#[test]
fn another_size_of_a_model_works_too() {
    let handy = Pretended::new();
    let bytes = contents("small-Q5_K_M.gguf", 2 * MB);
    handy.in_models("small-Q5_K_M.gguf", &bytes);
    let small = catalog().get("small").unwrap();
    assert!(!handy.store.is_installed(small));
    assert_eq!(handy.take().report.models, ["small"]);
    assert!(handy.store.is_installed(small));
    assert_eq!(fs::read(handy.store.path(small)).unwrap(), bytes);
    assert_eq!(handy.store.file(small).size, 2 * MB as u64);
    handy.store.delete(small).unwrap();
    assert!(handy.here().is_empty());

    // With both, only the one Yappr would download comes along.
    handy.in_models("small-Q8_0.gguf", &contents("small-Q8_0.gguf", 3 * MB + 5));
    assert_eq!(handy.take().report.models, ["small"]);
    assert_eq!(handy.here(), ["small-Q8_0.gguf"]);
}

#[test]
fn models_come_along_when_the_settings_are_damaged() {
    let handy = Pretended::new();
    handy.in_models("large-Q8_0.gguf", &contents("large-Q8_0.gguf", 5 * MB));
    handy.settings("{\"settings\": {\"selected_");
    let outcome = handy.take();
    assert_eq!(outcome.report.models, ["large"]);
    assert_eq!(outcome.settings, None);
    assert_eq!(outcome.report.left, ["Handy’s settings can’t be read."]);
}

#[test]
fn a_model_without_enough_space_is_not_copied() {
    let handy = Pretended::new();
    let from = handy.temp.0.join("huge");
    let huge = fs::File::create(&from).unwrap();
    huge.set_len(1 << 40).unwrap();
    let probe = fs::File::create(handy.temp.0.join("probe")).unwrap();
    if clone_file(&fs::File::open(&from).unwrap(), &probe) {
        // This file system needs no space for a copy.
        return;
    }
    let model = catalog().get("large").unwrap();
    let candidate = Candidate {
        path: from,
        size: 1 << 40,
        entries: vec![(model, model.file())],
    };
    let result = bring(&candidate, &handy.store, &Stop::default(), &mut |_| {
        panic!("nothing is copied")
    });
    assert!(matches!(result, Err(DownloadError::DiskFull)), "{result:?}");
    assert!(handy.here().is_empty());
}

#[test]
fn handy_is_only_noticed_if_it_was_used() {
    let handy = Pretended::new();
    let look = || handy.places.look(catalog(), &handy.store);
    assert_eq!(look(), None, "an empty folder");
    assert_eq!(Places::default().look(catalog(), &handy.store), None);
    // The cache alone may be from another program.
    handy.in_cache(
        "models--handy-computer--small-gguf",
        "main",
        "small-Q8_0.gguf",
        &contents("small-Q8_0.gguf", 3 * MB + 5),
    );
    let elsewhere = Places {
        data: vec![handy.temp.0.join("nowhere")],
        ..handy.places.clone()
    };
    assert_eq!(elsewhere.look(catalog(), &handy.store), None);
    handy.settings("{}");
    assert_eq!(
        look(),
        Some(Found {
            settings: true,
            models: vec!["small".into()]
        })
    );
}

#[test]
fn folders_follow_the_variables() {
    let find = |pairs: &[(&str, &str)]| {
        Places::find(|name| pairs.iter().find(|p| p.0 == name).map(|p| p.1.into()))
    };
    let usual = find(&[("HOME", "/home/me"), ("XDG_DATA_HOME", "relative")]);
    assert_eq!(
        usual.data,
        [PathBuf::from("/home/me/.local/share/com.pais.handy")]
    );
    assert_eq!(
        usual.caches,
        [PathBuf::from("/home/me/.cache/huggingface/hub")]
    );
    let moved = find(&[
        ("HOME", "/home/me"),
        ("XDG_DATA_HOME", "/data"),
        ("HF_HOME", "/models"),
    ]);
    assert_eq!(moved.data[0], PathBuf::from("/data/com.pais.handy"));
    assert_eq!(moved.caches[0], PathBuf::from("/models/hub"));
    assert_eq!((moved.data.len(), moved.caches.len()), (2, 2));
}
