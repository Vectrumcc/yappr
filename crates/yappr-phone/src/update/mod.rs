//! Updating the app itself.
//!
//! `release` finds a newer version, gets it and checks who signed it, `news`
//! says what's new. Here is decided when to look, whether a file may be
//! installed and when. Android's part only looks into files, hands them over
//! and says what came of it.
//!
//! The order after a tap on "Update": [`Updates::begin`], [`Updates::get`],
//! [`Updates::allow`], [`Updates::quiet`], and [`Updates::ended`] if this app is
//! still there afterwards. Each can end it.
//!
//! An app without this never opens [`Updates`], see `mobile/README.md`.

mod news;
mod release;

use crate::{Event, Phone, lock, milliseconds, saved};
use release::{NoFile, NoList, Stop};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use yappr_link::files::write_private;

pub use release::{Genuine, Offer, Source, file_name, trusted_comment};

const DAY: u64 = 24 * 60 * 60 * 1000;
/// If GitHub wasn't even reached, it wasn't asked either.
const HOUR: u64 = 60 * 60 * 1000;

/// Why there is no update. The screens have words for these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Problem {
    /// The connection is missing or broke off.
    Offline,
    /// GitHub doesn't want to right now.
    Busy,
    /// The version isn't there any more.
    Gone,
    Space,
    /// The file can't be saved for another reason.
    Storage,
    /// Something is missing in it.
    Damaged,
    /// This project didn't sign it.
    NotGenuine,
    /// It isn't this app, or not a newer one.
    WrongApp,
    /// The installed app comes from someone else, who built it themselves.
    OtherKey,
    /// The phone's Android is too old for it, or its processor another one.
    TooOld,
    /// Something on the phone doesn't allow it.
    Blocked,
    /// Android checks who made an app, and couldn't.
    Unverified,
    /// Android had another reason.
    Android,
}

/// How far a tap on "Update" has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "at", rename_all = "kebab-case")]
pub enum Step {
    Downloading {
        percent: u32,
    },
    Checking,
    /// Until nobody dictates.
    Waiting,
    /// It is Android's turn, and that of whoever has to confirm.
    Installing,
}

/// What the screens show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    /// A newer version, unless this is turned off.
    pub offer: Option<Offer>,
    /// It is on the phone already.
    pub downloaded: bool,
    /// Someone doesn't want to hear about it now.
    pub later: bool,
    pub step: Option<Step>,
    pub problem: Option<Problem>,
    /// This version is new here, and nobody has seen that yet.
    pub updated: Option<Updated>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Updated {
    pub version: Version,
    pub news: Vec<String>,
}

/// What Android says about the installed app or about a file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct App {
    pub package: String,
    pub version: String,
    /// The number that only ever goes up.
    pub code: i64,
    /// Checksums of the certificates it is signed with.
    pub signers: Vec<String>,
}

/// What came of handing it to Android.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Someone said no. That is fine.
    Declined,
    Problem(Problem),
}

impl Outcome {
    /// From the numbers of Android's `PackageInstaller`: its status, and why
    /// the check of who made an app failed, or -1.
    pub fn from_android(status: i32, verification: i32) -> Self {
        // Without it, "aborted" is only someone who said no.
        if verification >= 0 {
            return Self::Problem(match verification {
                1 => Problem::Offline,
                2 => Problem::Blocked,
                _ => Problem::Unverified,
            });
        }
        match status {
            2 => Self::Problem(Problem::Blocked),
            3 => Self::Declined,
            4 => Self::Problem(Problem::Damaged),
            5 => Self::Problem(Problem::OtherKey),
            6 => Self::Problem(Problem::Space),
            7 => Self::Problem(Problem::TooOld),
            // Nobody answered.
            8 => Self::Declined,
            _ => Self::Problem(Problem::Android),
        }
    }
}

/// `update.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// When GitHub may be asked again.
    next: u64,
    offer: Option<Offer>,
    later: Option<Version>,
    /// The version that ran last, and is known to be here.
    seen: Option<Version>,
}

struct Run {
    number: u64,
    stop: Stop,
    offer: Offer,
    step: Step,
}

struct Inner {
    on: bool,
    saved: Saved,
    asking: bool,
    /// What began with a tap and isn't over.
    run: Option<Run>,
    runs: u64,
    problem: Option<Problem>,
}

struct Shared {
    phone: Phone,
    source: Source,
    installed: Version,
    /// Only this app gets in here. It isn't the cache, which other apps can be
    /// given files from.
    dir: PathBuf,
    file: PathBuf,
    /// Never held while the phone calls its watchers.
    inner: Mutex<Inner>,
}

#[derive(Clone)]
pub struct Updates(Arc<Shared>);

impl Updates {
    /// `installed` is the version Android has. `None` if it can't be read,
    /// because then nothing is certain to be newer.
    pub fn open(phone: &Phone, installed: &str, source: Source) -> Option<Self> {
        let installed: Version = installed.parse().ok()?;
        let file = phone.0.dir.join("update.json");
        let mut kept: Saved = fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        // The first time there is nothing to tell.
        kept.seen.get_or_insert_with(|| installed.clone());
        let on = phone.snapshot().settings.updates;
        let updates = Self(Arc::new(Shared {
            phone: phone.clone(),
            source,
            dir: phone.0.dir.join("update"),
            installed,
            inner: Mutex::new(Inner {
                on,
                saved: kept,
                asking: false,
                run: None,
                runs: 0,
                problem: None,
            }),
            file,
        }));
        updates.tidy(&lock(&updates.0.inner));
        let weak = Arc::downgrade(&updates.0);
        phone.watch(move |event| {
            if let (Event::Link(now), Some(shared)) = (event, weak.upgrade()) {
                let updates = Self(shared);
                updates.switched(now.settings.updates);
                updates.look();
            }
        });
        updates.look();
        Some(updates)
    }

    pub fn view(&self) -> View {
        let inner = lock(&self.0.inner);
        let offer = self.offer(&inner);
        let seen = inner.saved.seen.as_ref();
        View {
            downloaded: offer
                .as_ref()
                .is_some_and(|o| Source::is_here(o, &self.0.dir)),
            later: offer.is_some()
                && offer.as_ref().map(|o| &o.version) == inner.saved.later.as_ref(),
            step: inner.run.as_ref().map(|r| r.step),
            problem: inner.problem.filter(|_| offer.is_some()),
            updated: seen
                .filter(|seen| **seen < self.0.installed)
                .map(|_| self.updated(&inner)),
            offer,
        }
    }

    /// Only what is newer. After an update, that version is still written down.
    fn offer(&self, inner: &Inner) -> Option<Offer> {
        let offer = inner.saved.offer.as_ref().filter(|_| inner.on)?;
        (offer.version > self.0.installed).then(|| offer.clone())
    }

    fn updated(&self, inner: &Inner) -> Updated {
        let version = self.0.installed.clone();
        let offer = inner.saved.offer.as_ref();
        let news = offer.filter(|o| o.version == version);
        Updated {
            news: news.map(|o| o.news.clone()).unwrap_or_default(),
            version,
        }
    }

    /// Someone has seen that this version is new.
    pub fn seen(&self) {
        let mut inner = lock(&self.0.inner);
        inner.saved.seen = Some(self.0.installed.clone());
        saved(self.save(&inner));
        drop(inner);
        self.tell();
    }

    /// Not now. The next version is mentioned again.
    pub fn later(&self) {
        let mut inner = lock(&self.0.inner);
        inner.saved.later = self.offer(&inner).map(|o| o.version);
        inner.problem = None;
        saved(self.save(&inner));
        drop(inner);
        self.tell();
    }

    fn save(&self, inner: &Inner) -> anyhow::Result<()> {
        write_private(&self.0.file, &serde_json::to_vec_pretty(&inner.saved)?)
    }

    fn tell(&self) {
        self.0.phone.tell(Event::Update);
    }

    /// Removes a file nobody needs any more, for example after the update.
    fn tidy(&self, inner: &Inner) {
        let needed = self
            .offer(inner)
            .is_some_and(|o| Source::is_here(&o, &self.0.dir));
        if !needed && inner.run.is_none() {
            let _ = fs::remove_dir_all(&self.0.dir);
        }
    }

    fn switched(&self, on: bool) {
        let mut inner = lock(&self.0.inner);
        if inner.on == on {
            return;
        }
        inner.on = on;
        inner.problem = None;
        if !on {
            if let Some(run) = inner.run.take() {
                run.stop.stop();
            }
            inner.saved.later = None;
        }
        self.tidy(&inner);
        saved(self.save(&inner));
        drop(inner);
        self.tell();
    }

    // --- Looking for one ---

    /// Asks GitHub if it's time to. Only while someone looks at the app: the
    /// keyboard and the bubble never cause it.
    fn look(&self) {
        if !self.0.phone.is_open() || !self.0.phone.snapshot().settings.setup_done {
            return;
        }
        let now = milliseconds();
        {
            let mut inner = lock(&self.0.inner);
            // A clock that was far ahead mustn't stop this for years.
            let early = now < inner.saved.next && inner.saved.next - now <= DAY;
            if !inner.on || inner.asking || inner.run.is_some() || early {
                return;
            }
            inner.saved.next = now + DAY;
            // If this can't be written down, every start would ask again.
            if let Err(e) = self.save(&inner) {
                log::error!("{e:#}");
                return;
            }
            inner.asking = true;
        }
        let updates = self.clone();
        thread::spawn(move || updates.ask());
    }

    fn ask(&self) {
        let newest = self.0.source.newest(&self.0.installed);
        let mut inner = lock(&self.0.inner);
        inner.asking = false;
        let changed = match newest {
            // What was found before is still true.
            Err(NoList::Failed) => return,
            Err(NoList::Unreached) => {
                inner.saved.next = milliseconds() + HOUR;
                false
            }
            // Someone was faster and is getting the version from before.
            Ok(_) if inner.run.is_some() => return,
            Ok(offer) => {
                let changed = inner.saved.offer != offer;
                inner.saved.offer = offer;
                self.tidy(&inner);
                changed
            }
        };
        saved(self.save(&inner));
        drop(inner);
        if changed {
            self.tell();
        }
    }

    // --- Installing it ---

    /// Someone tapped "Update". The number belongs to everything that follows.
    /// `None` if there is nothing to do.
    pub fn begin(&self) -> Option<u64> {
        let mut inner = lock(&self.0.inner);
        let offer = self.offer(&inner)?;
        if inner.run.is_some() {
            return None;
        }
        inner.runs += 1;
        let number = inner.runs;
        let step = if Source::is_here(&offer, &self.0.dir) {
            Step::Checking
        } else {
            Step::Downloading { percent: 0 }
        };
        inner.problem = None;
        inner.run = Some(Run {
            number,
            stop: Stop::default(),
            offer,
            step,
        });
        drop(inner);
        self.tell();
        Some(number)
    }

    /// Downloads it if it isn't here yet, and checks the signature. Takes as
    /// long as it takes.
    pub fn get(&self, run: u64) -> Option<Genuine> {
        let (offer, stop) = {
            let inner = lock(&self.0.inner);
            let run = inner.run.as_ref().filter(|r| r.number == run)?;
            (run.offer.clone(), run.stop.clone())
        };
        let mut progress = |percent| {
            let done = percent >= 100;
            let step = Step::Downloading { percent };
            self.step(run, if done { Step::Checking } else { step });
        };
        let got = self.0.source.get(&offer, &self.0.dir, &stop, &mut progress);
        match got {
            Ok(genuine) => {
                self.step(run, Step::Checking);
                (!stop.is_stopped()).then_some(genuine)
            }
            Err(NoFile::Stopped) => None,
            Err(NoFile::Problem(problem)) => {
                self.ended(run, Outcome::Problem(problem));
                None
            }
        }
    }

    /// Whether Android may get the file. `new` is what it says about it.
    pub fn allow(&self, run: u64, installed: &App, new: Option<&App>) -> bool {
        let offer = {
            let inner = lock(&self.0.inner);
            let Some(run) = inner.run.as_ref().filter(|r| r.number == run) else {
                return false;
            };
            run.offer.clone()
        };
        let problem = match new {
            // It is what the project signed, so this Android can't read it.
            None => Some(Problem::TooOld),
            Some(new) => refusal(installed, new, &offer.version),
        };
        if let Some(problem) = problem {
            log::warn!("version {} isn't installed: {problem:?}", offer.version);
            // Trying again can't change that.
            let _ = fs::remove_dir_all(&self.0.dir);
            self.ended(run, Outcome::Problem(problem));
        }
        problem.is_none()
    }

    /// Waits until nobody dictates, because Android ends the app, its keyboard
    /// and its bubble to update them. False if there is nothing to install any
    /// more, or if nobody looks at the app: then the file waits for another
    /// tap, and nothing opens in front of something else.
    pub fn quiet(&self, run: u64) -> bool {
        loop {
            {
                let mut inner = lock(&self.0.inner);
                if inner.run.as_ref().is_none_or(|r| r.number != run) {
                    return false;
                }
                if !self.0.phone.is_open() {
                    inner.run = None;
                    drop(inner);
                    self.tell();
                    return false;
                }
            }
            if !self.0.phone.is_dictating() {
                self.step(run, Step::Installing);
                return true;
            }
            self.step(run, Step::Waiting);
            thread::sleep(Duration::from_millis(200));
        }
    }

    /// Android is done with it, and this app is still the old one.
    pub fn ended(&self, run: u64, outcome: Outcome) {
        let mut inner = lock(&self.0.inner);
        if inner.run.as_ref().is_none_or(|r| r.number != run) {
            return;
        }
        inner.run = None;
        inner.problem = match outcome {
            Outcome::Declined => None,
            Outcome::Problem(problem) => Some(problem),
        };
        drop(inner);
        self.tell();
    }

    /// Someone changed their mind.
    pub fn cancel(&self) {
        let run = lock(&self.0.inner).run.take();
        if let Some(run) = run {
            run.stop.stop();
            self.tell();
        }
    }

    fn step(&self, run: u64, step: Step) {
        let mut inner = lock(&self.0.inner);
        let Some(run) = inner.run.as_mut().filter(|r| r.number == run) else {
            return;
        };
        if run.step != step {
            run.step = step;
            drop(inner);
            self.tell();
        }
    }
}

/// Android checks most of this again. It is done here too, so that a wrong
/// file never gets that far and the reason has words.
fn refusal(installed: &App, new: &App, wanted: &Version) -> Option<Problem> {
    let version: Option<Version> = new.version.parse().ok();
    let newer = new.code > installed.code && version.as_ref() == Some(wanted);
    if new.package != installed.package || !newer {
        return Some(Problem::WrongApp);
    }
    let sorted = |app: &App| {
        let mut signers = app.signers.clone();
        signers.sort();
        signers.dedup();
        signers
    };
    let signers = sorted(new);
    (signers.is_empty() || signers != sorted(installed)).then_some(Problem::OtherKey)
}

/// Where a test app gets its versions from: `update-source.json`, with the
/// address and key of a pretended GitHub. A finished app has no such code.
#[cfg(debug_assertions)]
pub fn source(dir: &Path) -> Option<Source> {
    #[derive(Deserialize)]
    struct Pretended {
        address: String,
        key: String,
    }
    match fs::read(dir.join("update-source.json")) {
        Ok(bytes) => {
            let from: Pretended = serde_json::from_slice(&bytes).ok()?;
            log::warn!("versions come from {}", from.address);
            Source::pretended(&from.address, &from.key, None)
        }
        Err(_) => Source::official(),
    }
}

#[cfg(not(debug_assertions))]
pub fn source(_: &Path) -> Option<Source> {
    Source::official()
}
