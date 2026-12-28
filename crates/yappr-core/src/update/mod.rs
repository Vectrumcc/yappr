//! Updating Yappr itself.
//!
//! `release` gets a new version and checks who signed it, `install` keeps
//! versions apart on disk and starts a new one as a trial, and `run` decides
//! who is updated when. The launcher script goes back to the old version if
//! the new one doesn't start.

pub mod install;
pub mod release;
pub mod run;

use std::time::Duration;

/// Everything the app needs to update itself. Missing when a package manager
/// installed it, or when no key is built in.
#[derive(Clone)]
pub struct Updater {
    pub installed: install::Installed,
    pub source: release::Source,
    pub times: Times,
}

#[derive(Debug, Clone, Copy)]
pub struct Times {
    pub between_checks: Duration,
    /// Updates by itself after this long without a dictation.
    pub idle: Duration,
    /// Before this computer restarts.
    pub countdown: Duration,
    /// Without any news from a computer that is being updated.
    pub patience: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            between_checks: Duration::from_secs(24 * 60 * 60),
            idle: Duration::from_secs(30 * 60),
            countdown: Duration::from_secs(8),
            patience: Duration::from_secs(5 * 60),
        }
    }
}
