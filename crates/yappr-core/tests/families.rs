//! One small model of every family that has one below 1 GB, with real speech.
//! Downloads about 5 GB the first time, so it only runs when asked for:
//!
//!     YAPPR_TEST_MODELS=~/yappr-test-models \
//!         cargo test -p yappr-core --test families -- --ignored --nocapture

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};
use yappr_core::{
    audio,
    catalog::{Model, catalog},
    download::{MODEL_HOST, Stop, Store, agent},
    engine::{CancelToken, LocalEngine},
    worker::{Engine, Speeds},
};

const LARGEST: u64 = 1_000_000_000;

#[test]
#[ignore = "downloads about 5 GB into YAPPR_TEST_MODELS"]
fn every_family_understands_real_speech() {
    let folder = PathBuf::from(std::env::var_os("YAPPR_TEST_MODELS").expect("YAPPR_TEST_MODELS"));
    let store = Store::new(folder.clone(), MODEL_HOST);
    let mut families: BTreeMap<&str, &Model> = BTreeMap::new();
    for model in catalog().speech_models() {
        let smallest = families.entry(&model.family).or_insert(model);
        if model.file().size < smallest.file().size {
            *smallest = model;
        }
    }
    families.retain(|_, m| m.file().size < LARGEST);
    // Only some of them: "whisper,moonshine".
    if let Ok(only) = std::env::var("YAPPR_TEST_FAMILIES") {
        families.retain(|name, _| only.split(',').any(|o| o == *name));
    }
    assert!(!families.is_empty());

    let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/speech/jfk.wav");
    let pcm = audio::read_wav(&clip).unwrap();
    let mut wrong = Vec::new();
    for (family, model) in families {
        store
            .download(&agent(), model, &Stop::default(), &mut |_| {})
            .unwrap_or_else(|e| panic!("{}: {e}", model.id));
        let speeds = Speeds::new(HashMap::new(), Box::new(|_, _, _| {}));
        let mut engine = LocalEngine::new(store.clone(), folder.join("vad"), speeds);
        let english = model.languages.iter().any(|l| l.starts_with("en"));
        let spoken = if english { "en" } else { &model.languages[0] };
        let started = std::time::Instant::now();
        let text = match engine.load(&model.id) {
            Ok(()) => engine
                .transcribe(&model.id, &pcm, &[spoken.to_owned()], &CancelToken::new())
                .map_err(|e| format!("{e:?}")),
            Err(e) => Err(format!("{e:?}")),
        };
        let seconds = started.elapsed().as_secs_f32();
        println!("{family} ({}, {seconds:.1} s): {text:?}", model.id);
        let understood = match &text {
            // What a model makes of a language it doesn't know is its business.
            Ok(Some(text)) => !english || text.to_lowercase().contains("country"),
            _ => false,
        };
        if !understood {
            wrong.push(model.id.as_str());
        }
    }
    assert!(wrong.is_empty(), "didn't work: {wrong:?}");
}
