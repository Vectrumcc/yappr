//! Versions side by side in `~/.local/share/yappr/app`, and the files the
//! launcher script and the app use to talk about a trial. The script explains
//! them.

use crate::{
    history::History,
    paths::{Paths, private_dir, write_private},
};
use anyhow::{Context, Result};
use semver::Version;
use std::{
    fs, io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Clone)]
pub struct Installed {
    app: PathBuf,
}

impl Installed {
    /// If the program in `folder` was installed by the install script.
    pub fn find(paths: &Paths, folder: &Path) -> Option<Self> {
        let app = fs::canonicalize(paths.data.join("app")).ok()?;
        let installed = Self { app };
        let expected = installed.version(&crate::version().parse().ok()?);
        (fs::canonicalize(folder).ok()? == expected && installed.launcher().is_file())
            .then_some(installed)
    }

    /// What starts the right version, even during a trial.
    pub fn launcher(&self) -> PathBuf {
        self.app.join("launcher")
    }
    fn trial(&self) -> PathBuf {
        self.app.join("trial")
    }
    fn trying(&self) -> PathBuf {
        self.app.join("trying")
    }
    fn failed(&self) -> PathBuf {
        self.app.join("failed")
    }
    fn backup(&self) -> PathBuf {
        self.app.join("backup")
    }
    fn current(&self) -> PathBuf {
        self.app.join("current")
    }
    pub fn versions(&self) -> PathBuf {
        self.app.join("versions")
    }
    pub fn version(&self, version: &Version) -> PathBuf {
        self.versions().join(version.to_string())
    }
    /// Where archives arrive.
    pub fn downloads(&self) -> PathBuf {
        self.app.join("downloads")
    }

    fn all(&self) -> Vec<Version> {
        let entries = fs::read_dir(self.versions()).into_iter().flatten();
        entries
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect()
    }

    /// The newest version that is here but newer than the one running.
    pub fn waiting(&self) -> Option<Version> {
        let mine: Version = crate::version().parse().ok()?;
        self.all().into_iter().filter(|v| *v > mine).max()
    }

    pub fn remove(&self, version: &Version) {
        let _ = fs::remove_dir_all(self.version(version));
    }

    /// Makes the next start a trial of `version`. The history and settings
    /// are put aside, because the new version may change them for good.
    pub fn prepare_trial(&self, version: &Version, paths: &Paths, history: &History) -> Result<()> {
        let backup = self.backup();
        let _ = fs::remove_dir_all(&backup);
        private_dir(&backup)?;
        history.copy_to(&backup.join("yappr.db"))?;
        match fs::read(paths.settings()) {
            Ok(settings) => write_private(&backup.join("settings.toml"), &settings)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).context("the settings can't be backed up"),
        }
        let _ = fs::remove_file(self.failed());
        write_private(&self.trial(), format!("{version}\n").as_bytes())
    }

    /// Whether this is a trial that isn't decided yet.
    pub fn is_trial(&self) -> bool {
        fs::read_to_string(self.trying()).is_ok_and(|t| t.lines().next() == Some(crate::version()))
    }

    /// Quitting early says nothing about whether this version works. Without
    /// this the launcher would take it for a failure and go back.
    pub fn postpone(&self) {
        if self.is_trial()
            && let Err(e) =
                write_private(&self.trial(), format!("{}\n", crate::version()).as_bytes())
                    .and_then(|()| Ok(fs::remove_file(self.trying())?))
        {
            log::warn!("the trial can't be put off: {e:#}");
        }
    }

    /// The running version works, so it stays.
    pub fn confirm(&self) -> Result<()> {
        let before = fs::read_link(self.current())
            .ok()
            .and_then(|p| p.file_name()?.to_str()?.parse::<Version>().ok());
        let link = self.app.join("current.new");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(Path::new("versions").join(crate::version()), &link)?;
        fs::rename(&link, self.current()).context("the new version can't be kept")?;
        // The order matters: from here on the launcher keeps it as well.
        fs::remove_file(self.trying())?;
        let _ = fs::remove_dir_all(self.backup());
        let _ = fs::remove_dir_all(self.downloads());
        for old in self.all() {
            if Some(&old) != before.as_ref() && old.to_string() != crate::version() {
                self.remove(&old);
            }
        }
        Ok(())
    }

    /// The version that was tried and didn't start, once.
    pub fn take_failed(&self) -> Option<Version> {
        let text = fs::read_to_string(self.failed()).ok()?;
        let _ = fs::remove_file(self.failed());
        // Only if it's empty. Otherwise something couldn't be put back.
        let _ = fs::remove_dir(self.backup());
        let version = text.lines().next()?.parse().ok()?;
        self.remove(&version);
        Some(version)
    }

    /// Replaces this process. Only comes back if that isn't possible.
    pub fn restart(&self, window: bool) -> io::Error {
        let mut command = Command::new(self.launcher());
        if !window {
            command.arg("--background");
        }
        command.exec()
    }
}
