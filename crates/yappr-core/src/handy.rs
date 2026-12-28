//! Moving in from Handy: its settings and the models it already downloaded.
//!
//! Handy's own files are only ever read. A model is accepted by its contents,
//! with the same check a download gets, and Yappr gets a copy of its own.

mod settings;

pub use settings::{Later, Translated, hyprland_key};

use crate::{
    catalog::{Catalog, File, Model},
    download::{DownloadError, RESERVE, Stop, Store, free_space, hex},
    recorder::Device,
    settings::Settings,
    view::model_name,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Seek, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
};

/// Where Handy may have put things.
#[derive(Debug, Clone, Default)]
pub struct Places {
    /// Its own folder, best guess first.
    pub data: Vec<PathBuf>,
    /// The Hugging Face caches it downloads to. Other programs use them too.
    pub caches: Vec<PathBuf>,
}

/// Handy's identifier, which is also what its folder is called.
const FOLDER: &str = "com.pais.handy";
const SETTINGS: &str = "settings_store.json";

impl Places {
    pub fn from_env() -> Self {
        Self::find(|name| std::env::var_os(name).map(PathBuf::from))
    }

    fn find(variable: impl Fn(&str) -> Option<PathBuf>) -> Self {
        let absolute = |name| variable(name).filter(|p| p.is_absolute());
        let home = absolute("HOME");
        let usual = |folder: &str| home.as_ref().map(|h| h.join(folder));
        // Both, because Yappr may have been started with other variables.
        let both = |set: Option<PathBuf>, usual: Option<PathBuf>| {
            let mut found: Vec<PathBuf> = set.into_iter().chain(usual).collect();
            found.dedup();
            found
        };
        Self {
            data: both(
                absolute("XDG_DATA_HOME").map(|d| d.join(FOLDER)),
                usual(".local/share").map(|d| d.join(FOLDER)),
            ),
            caches: both(
                absolute("HF_HOME").map(|d| d.join("hub")),
                usual(".cache/huggingface/hub"),
            ),
        }
    }

    fn folder(&self) -> Option<&Path> {
        self.data.iter().map(PathBuf::as_path).find(|d| d.is_dir())
    }

    /// Whether there is anything to take over. Only looks at names and sizes.
    pub fn look(&self, catalog: &'static Catalog, store: &Store) -> Option<Found> {
        let folder = self.folder()?;
        let settings = folder.join(SETTINGS).is_file();
        let scan = scan(catalog, folder, &self.caches);
        let mut models: Vec<String> = Vec::new();
        for c in &scan.candidates {
            let model = c.likely();
            if model.role == "asr" && !store.is_installed(model) && !models.contains(&model.id) {
                models.push(model.id.clone());
            }
        }
        (settings || !scan.candidates.is_empty() || !scan.skipped.is_empty())
            .then_some(Found { settings, models })
    }
}

/// Handy is on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub settings: bool,
    /// Models that look right and aren't in Yappr yet.
    pub models: Vec<String>,
}

/// What the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub found: Option<Found>,
    pub stage: Stage,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Stage {
    #[default]
    Idle,
    /// In percent.
    Running(u32),
    Done(Report),
}

impl Shown {
    /// Whether some of the settings came from Handy.
    pub fn has_settings(&self) -> bool {
        matches!(&self.stage, Stage::Done(report) if !report.settings.is_empty())
    }
}

/// How it went, for people.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Models that are here now, by id.
    pub models: Vec<String>,
    /// The ones that already were.
    pub already: Vec<String>,
    /// "your microphone"
    pub settings: Vec<String>,
    /// What wasn't taken over, in sentences.
    pub left: Vec<String>,
}

impl Report {
    /// What was taken over, a line for each kind of thing.
    pub fn taken(&self) -> Vec<String> {
        let names = |ids: &[String]| list(&ids.iter().map(|m| model_name(m)).collect::<Vec<_>>());
        let mut lines = Vec::new();
        if !self.models.is_empty() {
            let word = if self.models.len() == 1 {
                "Model"
            } else {
                "Models"
            };
            lines.push(format!("{word}: {}", names(&self.models)));
        }
        if !self.already.is_empty() {
            lines.push(format!("Already here: {}", names(&self.already)));
        }
        if !self.settings.is_empty() {
            lines.push(format!("Settings: {}", list(&self.settings)));
        }
        lines
    }
}

/// "a", "a and b", "a, b and c".
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Everything ready for the hub to put into place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    pub report: Report,
    pub settings: Option<NewSettings>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewSettings {
    translated: Translated,
    devices: Vec<Device>,
}

impl NewSettings {
    pub fn apply(&self, settings: &mut Settings) {
        self.translated.apply(&self.devices, settings);
    }

    /// The model Handy used. It may not be here.
    pub fn model(&self) -> Option<&str> {
        self.translated.model.as_deref()
    }

    pub fn list(&self) -> Vec<String> {
        self.translated.list()
    }
}

/// Copies the models and reads the settings. Takes a while, so it needs a
/// thread of its own. `None` if it was stopped: models that were complete by
/// then stay, and the settings aren't touched.
pub fn take_over(
    places: &Places,
    catalog: &'static Catalog,
    store: &Store,
    with_settings: bool,
    devices: impl FnOnce() -> Vec<Device>,
    stop: &Stop,
    progress: &mut dyn FnMut(u32),
) -> Option<Outcome> {
    let mut outcome = Outcome::default();
    let Some(folder) = places.folder() else {
        outcome
            .report
            .left
            .push("Handy isn’t here any more.".into());
        return Some(outcome);
    };
    let scan = scan(catalog, folder, &places.caches);
    outcome.report = take_models(scan, store, stop, progress)?;
    let file = folder.join(SETTINGS);
    if with_settings && file.is_file() {
        match settings::translate(&file, catalog) {
            Some(mut translated) => {
                let left = std::mem::take(&mut translated.left);
                outcome.report.left.extend(left);
                let devices = if translated.microphone.is_some() {
                    devices()
                } else {
                    Vec::new()
                };
                outcome.settings = Some(NewSettings {
                    translated,
                    devices,
                });
            }
            None => {
                let words = "Handy’s settings can’t be read.";
                outcome.report.left.push(words.into());
            }
        }
    }
    (!stop.is_stopped()).then_some(outcome)
}

// --- Finding models ---

/// A file that has the size of a model in the list.
#[derive(Debug, Clone)]
struct Candidate {
    path: PathBuf,
    size: u64,
    /// All that have this size. The one with the same name comes first.
    entries: Vec<(&'static Model, &'static File)>,
}

impl Candidate {
    fn likely(&self) -> &'static Model {
        self.entries[0].0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    OldFormat,
    /// Another version than the one in the list, or a model of the user's own.
    NotListed,
    Damaged,
    NoSpace,
    Unreadable,
}

#[derive(Debug, Default)]
struct Scan {
    candidates: Vec<Candidate>,
    skipped: Vec<(Why, String)>,
}

/// What Handy downloaded before it used this format, by the names on disk.
const OLD: [(&str, &str); 17] = [
    ("ggml-small.bin", "Whisper Small"),
    ("whisper-medium-q4_1.bin", "Whisper Medium"),
    ("ggml-large-v3-turbo.bin", "Whisper Turbo"),
    ("ggml-large-v3-q5_0.bin", "Whisper Large"),
    ("breeze-asr-q5_k.bin", "Breeze ASR"),
    ("parakeet-tdt-0.6b-v2-int8", "Parakeet V2"),
    ("parakeet-tdt-0.6b-v3-int8", "Parakeet V3"),
    ("moonshine-base", "Moonshine Base"),
    ("moonshine-tiny-streaming-en", "Moonshine V2 Tiny"),
    ("moonshine-small-streaming-en", "Moonshine V2 Small"),
    ("moonshine-medium-streaming-en", "Moonshine V2 Medium"),
    ("sense-voice-int8", "SenseVoice"),
    ("giga-am-v3-int8", "GigaAM v3"),
    ("giga-am-v3.int8.onnx", "GigaAM v3"),
    ("canary-180m-flash", "Canary 180M Flash"),
    ("canary-1b-v2", "Canary 1B v2"),
    ("cohere-int8", "Cohere"),
];

type Entry = (&'static Model, &'static File);

/// Every file Yappr can use, whichever size of a model it is.
fn entries(catalog: &'static Catalog) -> Vec<Entry> {
    let detector = std::iter::once(catalog.detector());
    catalog
        .speech_models()
        .chain(detector)
        .flat_map(|m| Store::files(m).map(move |f| (m, f)))
        .collect()
}

fn files_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(name, _)| !name.starts_with('.'))
        .collect();
    found.sort();
    found
}

fn scan(catalog: &'static Catalog, folder: &Path, caches: &[PathBuf]) -> Scan {
    let entries = entries(catalog);
    let mut scan = Scan::default();
    let mut seen = HashSet::new();
    for (name, path) in files_in(&folder.join("models")) {
        // Some of the old ones are folders.
        if let Some((_, name)) = OLD.iter().find(|(file, _)| *file == name) {
            scan.skip(Why::OldFormat, name);
            continue;
        }
        match name.rsplit_once('.') {
            Some((_, "gguf")) if path.is_file() => scan.add(&entries, &name, path, &mut seen),
            Some((stem, "bin" | "onnx")) if path.is_file() => scan.skip(Why::OldFormat, stem),
            _ => {}
        }
    }
    // Only the repositories from the list: the rest of the cache may be
    // anybody's.
    let mut repositories: Vec<&str> = entries.iter().map(|(m, _)| m.repository.as_str()).collect();
    repositories.sort_unstable();
    repositories.dedup();
    for cache in caches {
        for repository in &repositories {
            let name = format!("models--{}", repository.replace('/', "--"));
            for (_, snapshot) in files_in(&cache.join(name).join("snapshots")) {
                for (name, path) in files_in(&snapshot) {
                    if name.ends_with(".gguf") && path.is_file() {
                        scan.add(&entries, &name, path, &mut seen);
                    }
                }
            }
        }
    }
    // The size Yappr would download comes first, then the most accurate one.
    scan.candidates.sort_by_key(|c| {
        let (model, file) = c.entries[0];
        (file.sha256 != model.file().sha256, u64::MAX - c.size)
    });
    scan
}

impl Scan {
    fn skip(&mut self, why: Why, name: &str) {
        let one = (why, name.to_owned());
        if !self.skipped.contains(&one) {
            self.skipped.push(one);
        }
    }

    fn add(&mut self, entries: &[Entry], name: &str, path: PathBuf, seen: &mut HashSet<PathBuf>) {
        // Snapshots of the cache share their files.
        let Ok(real) = path.canonicalize() else {
            return;
        };
        if !seen.insert(real) {
            return;
        }
        let size = fs::metadata(&path).map_or(0, |m| m.len());
        let mut fitting: Vec<Entry> = entries
            .iter()
            .filter(|(_, f)| f.size == size)
            .copied()
            .collect();
        fitting.sort_by_key(|(_, f)| f.filename != name);
        if fitting.is_empty() {
            let known = entries.iter().find(|(_, f)| f.filename == name);
            let stem = name.strip_suffix(".gguf").unwrap_or(name);
            self.skip(Why::NotListed, known.map_or(stem, |(m, _)| &m.name));
        } else {
            self.candidates.push(Candidate {
                path,
                size,
                entries: fitting,
            });
        }
    }
}

// --- Taking them over ---

/// `None` if it was stopped.
fn take_models(
    scan: Scan,
    store: &Store,
    stop: &Stop,
    progress: &mut dyn FnMut(u32),
) -> Option<Report> {
    let mut report = Report::default();
    let mut skipped = scan.skipped;
    let mut wanted = Vec::new();
    for c in scan.candidates {
        let model = c.likely();
        if !store.is_installed(model) {
            wanted.push(c);
        } else if model.role == "asr" && !report.already.contains(&model.id) {
            report.already.push(model.id.clone());
        }
    }
    let total: u64 = wanted.iter().map(|c| c.size).sum();
    let mut before = 0;
    let mut told = None;
    let mut tell = |have: u64| {
        let percent = (have * 100).checked_div(total).unwrap_or(100) as u32;
        if told != Some(percent) {
            told = Some(percent);
            progress(percent);
        }
    };
    tell(0);
    for c in wanted {
        let model = c.likely();
        // Handy can have the same one in several sizes. One is enough.
        if !store.is_installed(model) {
            let result = bring(&c, store, stop, &mut |have| tell(before + have));
            let why = match result {
                Ok(model) => {
                    log::info!("took over {} from Handy", model.id);
                    if model.role == "asr" && !report.models.contains(&model.id) {
                        report.models.push(model.id.clone());
                    }
                    None
                }
                Err(DownloadError::Cancelled) => return None,
                Err(DownloadError::DiskFull) => Some(Why::NoSpace),
                Err(DownloadError::Damaged) => Some(Why::Damaged),
                Err(e) => {
                    log::warn!("{} can't be taken over: {e}", model.id);
                    Some(Why::Unreadable)
                }
            };
            if let Some(why) = why
                && model.role == "asr"
            {
                skipped.push((why, model.name.clone()));
            }
        }
        before += c.size;
        tell(before);
    }
    // Another file may have been fine.
    let here: Vec<String> = report
        .models
        .iter()
        .chain(&report.already)
        .map(|m| model_name(m))
        .collect();
    skipped.retain(|(why, name)| *why == Why::OldFormat || !here.contains(name));
    report.left = explain(skipped);
    (!stop.is_stopped()).then_some(report)
}

fn explain(mut skipped: Vec<(Why, String)>) -> Vec<String> {
    skipped.sort();
    skipped.dedup();
    let groups = skipped.chunk_by(|a, b| a.0 == b.0);
    groups
        .map(|group| {
            let names: Vec<String> = group.iter().map(|(_, name)| name.clone()).collect();
            let (names, one) = (list(&names), names.len() == 1);
            let say = |is: &str, are: &str| format!("{names} {}", if one { is } else { are });
            match group[0].0 {
                Why::OldFormat => format!(
                    "{} in an old format that Yappr can’t use. There are new ones in Models.",
                    say("is", "are")
                ),
                Why::NotListed => say("isn’t a model Yappr knows.", "aren’t models Yappr knows."),
                Why::Damaged => format!("{} damaged in Handy’s folder.", say("is", "are")),
                Why::NoSpace => format!("There isn’t enough space for {names}."),
                Why::Unreadable => format!("{names} couldn’t be copied."),
            }
        })
        .collect()
}

/// The copy on its way. Hidden, and always the same name, so that a crash
/// leaves one at most.
fn unfinished(store: &Store) -> PathBuf {
    store.dir().join(".from-handy.part")
}

/// Removes what a crash may have left.
pub fn clean_up(store: &Store) {
    let _ = fs::remove_file(unfinished(store));
}

/// Goes away unless it got its final name.
struct Draft(PathBuf);

impl Drop for Draft {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Copies one file and checks the copy. Says which model it really is.
fn bring(
    from: &Candidate,
    store: &Store,
    stop: &Stop,
    progress: &mut dyn FnMut(u64),
) -> Result<&'static Model, DownloadError> {
    let mut source = fs::File::open(&from.path)?;
    let draft = Draft(unfinished(store));
    let mut copy = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&draft.0)?;
    let checksum = if clone_file(&source, &copy) {
        copy.rewind()?;
        pump(&mut copy, None, from.size, stop, progress)?
    } else {
        if free_space(store.dir()) < from.size.saturating_add(RESERVE) {
            return Err(DownloadError::DiskFull);
        }
        pump(&mut source, Some(&mut copy), from.size, stop, progress)?
    };
    let (model, file) = from
        .entries
        .iter()
        .find(|(_, f)| f.sha256.eq_ignore_ascii_case(&checksum))
        .ok_or(DownloadError::Damaged)?;
    copy.sync_all()?;
    if !store.is_installed(model) {
        fs::rename(&draft.0, store.dir().join(&file.filename))?;
    }
    Ok(model)
}

/// Shares the contents with the original until one of them changes. Takes no
/// time and no space, but only some file systems can do it.
fn clone_file(from: &fs::File, to: &fs::File) -> bool {
    // SAFETY: two open files, and the call only reads the number of the first.
    unsafe { libc::ioctl(to.as_raw_fd(), libc::FICLONE, from.as_raw_fd()) == 0 }
}

/// Reads `size` bytes, writes them to `to` and gives their checksum.
fn pump(
    from: &mut dyn Read,
    mut to: Option<&mut fs::File>,
    size: u64,
    stop: &Stop,
    progress: &mut dyn FnMut(u64),
) -> Result<String, DownloadError> {
    let mut hash = Sha256::new();
    let mut have = 0;
    let mut buffer = vec![0; 1 << 20];
    loop {
        if stop.is_stopped() {
            return Err(DownloadError::Cancelled);
        }
        let n = match from.read(&mut buffer) {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        };
        if n == 0 {
            break;
        }
        have += n as u64;
        if have > size {
            break;
        }
        hash.update(&buffer[..n]);
        if let Some(to) = &mut to {
            to.write_all(&buffer[..n])?;
        }
        progress(have);
    }
    // Handy changed it in the meantime.
    if have != size {
        return Err(DownloadError::Damaged);
    }
    Ok(hex(&hash.finalize()))
}

#[cfg(test)]
mod tests;
