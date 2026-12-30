//! What was copied lately, for those who turned that on. It's only in memory and
//! only for an hour. What someone pins is written down.

use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

const FILE: &str = "pinned.json";
/// In milliseconds.
const AN_HOUR: u64 = 60 * 60 * 1000;
const MOST: usize = 20;
const MOST_PINNED: usize = 50;
/// Longer texts are only pasted, not kept.
const LONGEST: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Clip {
    pub text: String,
    pub pinned: bool,
}

pub struct Clips {
    file: PathBuf,
    /// The newest first, with when it was copied.
    recent: Vec<(u64, String)>,
    pinned: Vec<String>,
}

impl Clips {
    pub fn load(dir: &Path) -> Self {
        let file = dir.join(FILE);
        let pinned = fs::read(&file).map_or(Vec::new(), |bytes| {
            serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                // The reason could quote a text.
                log::error!("the pinned texts are damaged");
                Vec::new()
            })
        });
        Self {
            file,
            recent: Vec::new(),
            pinned,
        }
    }

    /// False if it isn't kept.
    pub fn copied(&mut self, text: &str, now: u64) -> bool {
        if text.trim().is_empty() || text.len() > LONGEST {
            return false;
        }
        self.recent.retain(|(_, t)| t != text);
        self.recent.insert(0, (now, text.to_owned()));
        self.recent.truncate(MOST);
        true
    }

    /// The pinned ones first.
    pub fn all(&mut self, now: u64) -> Vec<Clip> {
        self.recent
            .retain(|(at, _)| now.saturating_sub(*at) < AN_HOUR);
        let pinned = self.pinned.iter().map(|text| (text, true));
        let recent = self.recent.iter().map(|(_, text)| (text, false));
        let recent = recent.filter(|(text, _)| !self.pinned.contains(text));
        pinned
            .chain(recent)
            .map(|(text, pinned)| Clip {
                text: text.clone(),
                pinned,
            })
            .collect()
    }

    pub fn pin(&mut self, text: &str, on: bool, now: u64) {
        let was = self.pinned.iter().any(|t| t == text);
        self.pinned.retain(|t| t != text);
        if on {
            self.pinned.insert(0, text.to_owned());
            self.pinned.truncate(MOST_PINNED);
        } else if was {
            // It doesn't vanish under the finger.
            self.copied(text, now);
        }
    }

    pub fn delete(&mut self, text: &str) {
        self.recent.retain(|(_, t)| t != text);
        self.pinned.retain(|t| t != text);
    }

    /// Someone turned it off. What they pinned is there if they turn it on again.
    pub fn forget_recent(&mut self) {
        self.recent.clear();
    }

    /// The file with the pinned ones, and what belongs in it.
    pub fn to_save(&self) -> (PathBuf, Vec<u8>) {
        let bytes = serde_json::to_vec(&self.pinned).unwrap_or_default();
        (self.file.clone(), bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(clips: &mut Clips, now: u64) -> Vec<String> {
        clips.all(now).into_iter().map(|c| c.text).collect()
    }

    #[test]
    fn what_was_copied_is_there_for_an_hour() {
        let mut clips = Clips::load(Path::new("/nowhere"));
        assert!(clips.copied("one", 0));
        clips.copied("two", 1000);
        clips.copied("one", 2000);
        assert_eq!(texts(&mut clips, 3000), ["one", "two"], "never twice");
        assert_eq!(texts(&mut clips, AN_HOUR + 1500), ["one"]);
        assert!(texts(&mut clips, AN_HOUR + 2000).is_empty());
        assert!(!clips.copied(" \n", 0));
        assert!(!clips.copied(&"long ".repeat(LONGEST), 0));
    }

    #[test]
    fn what_is_pinned_stays_and_comes_first() {
        let mut clips = Clips::load(Path::new("/nowhere"));
        clips.copied("address", 0);
        clips.pin("address", true, 0);
        clips.copied("new", AN_HOUR);
        assert_eq!(texts(&mut clips, 2 * AN_HOUR - 1), ["address", "new"]);
        clips.forget_recent();
        assert_eq!(texts(&mut clips, AN_HOUR), ["address"]);
        clips.pin("address", false, AN_HOUR);
        assert_eq!(texts(&mut clips, AN_HOUR), ["address"]);
        clips.delete("address");
        assert!(texts(&mut clips, AN_HOUR).is_empty());
    }

    #[test]
    fn it_never_grows_without_end() {
        let mut clips = Clips::load(Path::new("/nowhere"));
        for n in 0..100 {
            clips.copied(&n.to_string(), n);
            clips.pin(&format!("pinned {n}"), true, n);
        }
        assert_eq!(clips.all(100).len(), MOST + MOST_PINNED);
        assert_eq!(clips.all(100)[0].text, "pinned 99");
    }
}
