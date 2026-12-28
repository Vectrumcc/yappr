//! Everything in Yappr that has no user interface.

pub mod app;
pub mod audio;
pub mod catalog;
pub mod clock;
pub mod dictation;
pub mod download;
pub mod engine;
pub mod history;
pub mod insert;
pub mod ipc;
pub mod languages;
pub mod machine;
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
pub mod view;
pub mod vocab;
pub mod worker;

/// This version of Yappr.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
