//! Stand-ins for hardware, so the finished program can be tested on a machine
//! without a microphone or a desktop:
//!
//! - `YAPPR_TEST_MICROPHONE=speech.wav` plays a file instead of listening.
//! - `YAPPR_TEST_OUTPUT=typed.txt` appends to a file instead of typing.
//! - `YAPPR_TEST_ENGINE=words` always understands the same words.
//! - `YAPPR_TEST_MODEL_HOST` downloads models from somewhere else. Their
//!   checksums still have to match.

use std::{env, fs, io::Write, path::PathBuf, time::Duration};
use yappr_core::{
    app::Parts,
    download::MODEL_HOST,
    insert::{Desktop, Inserter, Outcome},
    paths::Paths,
    recorder::{FileMicrophone, Microphone, SystemMicrophone},
    settings::Insert,
    worker::{Engine, fake::Fixed},
};

struct File(PathBuf);

impl Inserter for File {
    fn insert(&mut self, text: &str, _: Insert) -> Outcome {
        let written = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0)
            .and_then(|mut f| f.write_all(text.as_bytes()));
        match written {
            Ok(()) => Outcome::Inserted,
            Err(_) => Outcome::Failed,
        }
    }
}

pub fn model_host() -> String {
    env::var("YAPPR_TEST_MODEL_HOST").unwrap_or_else(|_| MODEL_HOST.to_owned())
}

pub fn parts(paths: Paths) -> Parts {
    let microphone: Box<dyn Microphone> = match env::var_os("YAPPR_TEST_MICROPHONE") {
        Some(file) => Box::new(FileMicrophone::new(file.into())),
        None => Box::new(SystemMicrophone::default()),
    };
    let inserter: Box<dyn Inserter> = match env::var_os("YAPPR_TEST_OUTPUT") {
        Some(file) => Box::new(File(file.into())),
        None => Box::new(Desktop::default()),
    };
    let engine = env::var("YAPPR_TEST_ENGINE")
        .ok()
        .map(|words| Box::new(Fixed::new(&words, Duration::from_millis(50))) as Box<dyn Engine>);
    Parts {
        paths,
        microphone,
        inserter,
        engine,
        model_host: model_host(),
    }
}
