//! Everything in Yappr that has no user interface.

pub mod app;
pub mod audio;
pub mod catalog;
pub mod clock;
pub mod combination;
pub mod desktop;
pub mod dictation;
pub mod download;
pub mod engine;
pub mod gnome;
pub mod grading;
pub mod handy;
pub mod history;
pub mod insert;
pub mod ipc;
pub mod languages;
pub mod machine;
pub mod media;
pub mod net;
pub mod paths;
pub mod player;
pub mod recommend;
pub mod recorder;
pub mod recording;
pub mod repetition;
pub mod report;
pub mod service;
pub mod settings;
pub mod setup;
pub mod shortcuts;
pub mod subprocess;
pub mod update;
pub mod view;
pub mod vocab;
pub mod worker;

/// This version of Yappr. Tests of the updater can pretend to be another one,
/// but not in a finished build.
pub fn version() -> &'static str {
    #[cfg(debug_assertions)]
    {
        static PRETENDED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let pretended = PRETENDED.get_or_init(|| std::env::var("YAPPR_TEST_VERSION").ok());
        if let Some(version) = pretended {
            return version;
        }
    }
    env!("CARGO_PKG_VERSION")
}
