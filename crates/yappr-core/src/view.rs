//! A picture of everything the app shows. The app makes a new one after each
//! change, so drawing never waits for anything.

pub use crate::dictation::Phase;
use crate::{
    catalog::catalog,
    gnome,
    net::{
        client::{self, Link},
        protocol::{About, Download, Kind, UpdateProblem},
    },
    recommend::Machine,
    settings::{Press, Settings},
    worker::Problem,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// A short line in the overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The other computer is off, so this one does it.
    UsingThis,
    /// Nothing could be transcribed. The recording is in the history.
    Failed {
        entry: i64,
        reason: String,
    },
    /// Typing didn't work, so the text is on the clipboard.
    Copied,
    /// It's there because the user wants it there.
    OnClipboard,
    Microphone,
}

/// How trying an entry again with another model goes. Two texts to choose from
/// are in the history instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attempt {
    Working {
        model: String,
    },
    /// It wrote what was there already.
    Same {
        model: String,
    },
    Failed {
        model: String,
        why: Trouble,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    NoRecording,
    /// The model was deleted.
    ModelGone,
    OutOfMemory,
    /// It heard nobody speak.
    Silent,
    Failed,
    NotSaved,
}

impl Attempt {
    /// "Whisper Large wrote the same text"
    pub fn explain(&self) -> String {
        match self {
            Self::Working { model } => format!("{} is writing", model_name(model)),
            Self::Same { model } => format!("{} wrote the same text", model_name(model)),
            Self::Failed { model, why } => {
                let name = model_name(model);
                match why {
                    Trouble::NoRecording => "The recording is gone".into(),
                    Trouble::ModelGone => format!("{name} isn’t installed any more"),
                    Trouble::OutOfMemory => format!(
                        "There isn’t enough free memory for {name}. Close other apps or pick a smaller model"
                    ),
                    Trouble::Silent => format!("{name} heard nobody speak"),
                    Trouble::Failed => format!("{name} couldn’t transcribe this recording"),
                    Trouble::NotSaved => "The new text couldn’t be saved".into(),
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    pub id: String,
    pub link: Link,
    pub about: About,
    pub status: crate::net::protocol::Status,
}

impl Remote {
    pub fn new(id: &str, view: client::View) -> Self {
        Self {
            id: id.to_owned(),
            link: view.link,
            about: view.about,
            status: view.status,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.link == Link::Connected
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub about: About,
    pub last_used: i64,
    pub connected: bool,
    /// Whether it may put text at this computer's cursor.
    pub may_type: bool,
}

/// What the update widget shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Updates {
    /// "1.1.0"
    pub version: String,
    pub stage: Stage,
    /// In the order they are updated, this one last.
    pub computers: Vec<Updating>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Stage {
    #[default]
    None,
    Ready,
    Running {
        name: String,
        percent: u32,
    },
    /// This computer is about to restart.
    Restarting {
        seconds: u32,
    },
    Finished,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Updating {
    /// `None` is this computer.
    pub id: Option<String>,
    pub name: String,
    pub kind: Kind,
    pub step: Step,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Next,
    Working(u32),
    Restarting,
    Updated,
    /// Gets its update when it's back.
    Off,
    Failed(UpdateProblem),
}

/// Which commands the keys have sent so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Keys {
    pub start: u32,
    pub stop: u32,
    pub toggle: u32,
    pub cancel: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub settings: Settings,
    pub about: About,
    pub phase: Phase,
    pub notice: Option<Notice>,
    /// Speech models on this computer.
    pub installed: Vec<String>,
    pub downloads: Vec<Download>,
    /// `None` while the hardware is still being looked at.
    pub machine: Option<Machine>,
    pub remotes: Vec<Remote>,
    pub clients: Vec<Client>,
    /// Why sharing doesn't work although it is on.
    pub sharing_problem: Option<String>,
    /// Counts up when the history changes.
    pub history: u64,
    /// Entries being transcribed again.
    pub retrying: HashSet<i64>,
    /// The same with a model picked for it, and how that went.
    pub attempts: HashMap<i64, Attempt>,
    pub keys: Keys,
    /// Counts up when someone asks for the window.
    pub show: u64,
    /// The last text spoken while trying out, in the setup.
    pub tried: Option<String>,
    pub autostart: bool,
    /// The old Yappr is still running and in the way.
    pub old_app: bool,
    /// `None` on every other desktop.
    pub gnome: Option<gnome::State>,
    pub updates: Updates,
    pub handy: crate::handy::Shown,
    pub quitting: bool,
    /// Quitting only to come back as another version.
    pub restarting: bool,
}

impl View {
    /// The key to talk with. GNOME may have given Yappr another one.
    pub fn key(&self) -> &str {
        match self.gnome.as_ref().map(|g| &g.shortcut) {
            Some(gnome::Shortcut::On { key: Some(key), .. }) => key,
            _ => &self.settings.dictation.key,
        }
    }

    /// The key that cancels. GNOME may have given another one here as well.
    pub fn cancel_key(&self) -> String {
        match self.gnome.as_ref().map(|g| &g.shortcut) {
            Some(gnome::Shortcut::On {
                cancel: Some(key), ..
            }) => key.clone(),
            _ => self.settings.dictation.cancel_combination().to_string(),
        }
    }

    /// How the key works. A shortcut added to GNOME by hand can't tell when
    /// it's let go.
    pub fn press(&self) -> Press {
        match self.gnome.as_ref().map(|g| &g.shortcut) {
            Some(gnome::Shortcut::Missing | gnome::Shortcut::Refused) => Press::Once,
            _ => self.settings.dictation.press,
        }
    }

    /// "laptop" or "computer", for "this laptop".
    pub fn noun(&self) -> &'static str {
        self.about.kind.noun()
    }

    pub fn is_laptop(&self) -> bool {
        self.about.kind == Kind::Laptop
    }

    /// The other computer that should transcribe, if there is one.
    pub fn chosen(&self) -> Option<&Remote> {
        let id = self.settings.computers.transcribe_on.as_ref()?;
        self.remotes.iter().find(|r| r.id == *id)
    }

    /// Whether this computer can transcribe by itself.
    pub fn works_alone(&self) -> bool {
        self.settings
            .model
            .as_ref()
            .is_some_and(|m| self.installed.contains(m))
    }

    /// This computer fills in for one that can't be reached.
    pub fn is_stepping_in(&self) -> bool {
        self.settings.computers.step_in
            && self.works_alone()
            && self
                .chosen()
                .is_some_and(|r| !matches!(r.link, Link::Connected | Link::Connecting))
    }

    /// Whether an entry is being transcribed again, in one way or the other.
    pub fn is_trying(&self, entry: i64) -> bool {
        self.retrying.contains(&entry)
            || matches!(self.attempts.get(&entry), Some(Attempt::Working { .. }))
    }

    pub fn download(&self, model: &str) -> Option<&Download> {
        self.downloads.iter().find(|d| d.model == model)
    }
}

/// Said about a recording that has no text: "desktop didn't answer".
pub fn explain(problem: &Problem, remote: Option<&str>, noun: &str) -> String {
    let here = format!("this {noun}");
    problem.explain(remote.unwrap_or(&here))
}

/// A model's name, or its id if a newer Yappr knows more than this one.
pub fn model_name(id: &str) -> String {
    catalog()
        .get(id)
        .map_or_else(|| id.to_owned(), |m| m.name.clone())
}
