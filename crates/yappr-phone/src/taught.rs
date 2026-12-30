//! Words someone added on purpose, such as names. The phone and its computers
//! tell each other, so that each only has to be added once. Nothing that was
//! learned from typing is among them.

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use yappr_link::protocol::{Manage, Status, WORDS_AT_MOST, clean_word};

const FILE: &str = "words.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Added here, with the ids of the computers that are known to have it.
    own: BTreeMap<String, HashSet<String>>,
    /// Deleted here, with the ids of those that weren't told yet.
    deleted: BTreeMap<String, HashSet<String>>,
    /// What each computer has, by its id.
    theirs: BTreeMap<String, Vec<String>>,
}

pub struct Taught {
    file: PathBuf,
    saved: Saved,
    /// What the computers were told since they were connected.
    told: HashSet<(String, String)>,
}

/// A word, and the ids of the computers that know it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Word {
    pub text: String,
    pub computers: Vec<String>,
}

impl Taught {
    pub fn load(dir: &Path) -> Self {
        let file = dir.join(FILE);
        let saved = fs::read(&file).map_or_else(
            |_| Saved::default(),
            |bytes| {
                serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                    // The reason could quote a word.
                    log::error!("the list of words is damaged");
                    Saved::default()
                })
            },
        );
        Self {
            file,
            saved,
            told: HashSet::new(),
        }
    }

    /// Its file, and what belongs in it.
    pub fn to_save(&self) -> (PathBuf, Vec<u8>) {
        let bytes = serde_json::to_vec_pretty(&self.saved).unwrap_or_default();
        (self.file.clone(), bytes)
    }

    pub fn all(&self) -> Vec<Word> {
        let theirs = self.saved.theirs.values().flatten();
        let theirs = theirs.filter(|w| !self.saved.deleted.contains_key(*w));
        let mut all: Vec<&String> = self.saved.own.keys().chain(theirs).collect();
        all.sort_by_key(|w| (w.to_lowercase(), *w));
        all.dedup();
        all.into_iter()
            .map(|text| {
                let has = |(_, words): &(&String, &Vec<String>)| words.contains(text);
                let computers = self.saved.theirs.iter().filter(has);
                Word {
                    text: text.clone(),
                    computers: computers.map(|(id, _)| id.clone()).collect(),
                }
            })
            .collect()
    }

    /// False if it can't be one.
    pub fn add(&mut self, word: &str) -> bool {
        let Some(word) = clean_word(word) else {
            return false;
        };
        if self.saved.own.len() >= WORDS_AT_MOST && !self.saved.own.contains_key(&word) {
            return false;
        }
        self.saved.deleted.remove(&word);
        self.told.retain(|(_, w)| *w != word);
        self.saved.own.entry(word).or_default();
        true
    }

    /// Here and on all these computers.
    pub fn delete(&mut self, word: &str, computers: impl Iterator<Item = String>) {
        self.saved.own.remove(word);
        self.told.retain(|(_, w)| w != word);
        let computers: HashSet<String> = computers.collect();
        if !computers.is_empty() {
            self.saved.deleted.insert(word.to_owned(), computers);
        }
    }

    /// A computer is connected and says what it has. Returns what to tell it, and
    /// whether anything is new here.
    pub fn heard(&mut self, id: &str, status: &Status) -> (Vec<Manage>, bool) {
        // Older ones don't share theirs.
        let Some(theirs) = &status.words else {
            return (Vec::new(), false);
        };
        let before = self.saved.clone();
        // If it was cut off, nobody knows what is missing.
        let complete = theirs.len() < WORDS_AT_MOST;
        let mut tell = Vec::new();
        self.saved.own.retain(|word, known| {
            if theirs.contains(word) {
                known.insert(id.to_owned());
                return true;
            }
            // It had the word, so someone deleted it there.
            if complete && known.contains(id) {
                return false;
            }
            if complete && self.told.insert((id.to_owned(), word.clone())) {
                tell.push(Manage::Teach { word: word.clone() });
            }
            true
        });
        self.saved.deleted.retain(|word, left| {
            if !left.contains(id) {
                return !left.is_empty();
            }
            if theirs.contains(word) {
                if self.told.insert((id.to_owned(), word.clone())) {
                    tell.push(Manage::Unteach { word: word.clone() });
                }
                return true;
            }
            if complete {
                left.remove(id);
            }
            !left.is_empty()
        });
        self.saved.theirs.insert(id.to_owned(), theirs.clone());
        (tell, self.saved != before)
    }

    /// What it was told may not have arrived.
    pub fn lost(&mut self, id: &str) {
        self.told.retain(|(i, _)| i != id);
    }

    /// It isn't paired any more. Returns whether that changed anything.
    pub fn forget(&mut self, id: &str) -> bool {
        self.lost(id);
        let before = self.saved.clone();
        self.saved.theirs.remove(id);
        for known in self.saved.own.values_mut() {
            known.remove(id);
        }
        for left in self.saved.deleted.values_mut() {
            left.remove(id);
        }
        self.saved.deleted.retain(|_, left| !left.is_empty());
        self.saved != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nothing() -> Taught {
        Taught::load(Path::new("/nowhere"))
    }

    fn has(words: &[&str]) -> Status {
        Status {
            words: Some(words.iter().map(|&w| w.to_owned()).collect()),
            ..Status::default()
        }
    }

    fn texts(taught: &Taught) -> Vec<String> {
        taught.all().into_iter().map(|w| w.text).collect()
    }

    fn teach(word: &str) -> Manage {
        Manage::Teach { word: word.into() }
    }

    fn unteach(word: &str) -> Manage {
        Manage::Unteach { word: word.into() }
    }

    #[test]
    fn a_new_word_is_told_once_until_the_connection_is_lost() {
        let mut taught = nothing();
        assert!(taught.add("  Yappr "));
        assert!(!taught.add(" \n "));
        assert_eq!(taught.heard("pc", &has(&[])).0, [teach("Yappr")]);
        assert!(taught.heard("pc", &has(&[])).0.is_empty());
        taught.lost("pc");
        assert_eq!(taught.heard("pc", &has(&[])).0, [teach("Yappr")]);
        assert_eq!(taught.heard("tv", &has(&["Yappr"])).0, []);
        assert_eq!(taught.all()[0].computers, ["tv"]);
    }

    #[test]
    fn deleting_reaches_everyone_even_later() {
        let mut taught = nothing();
        taught.add("Yappr");
        taught.heard("pc", &has(&["Yappr", "Hyprland"]));
        taught.heard("tv", &has(&["Yappr"]));
        taught.delete("Yappr", ["pc".to_owned(), "tv".to_owned()].into_iter());
        assert_eq!(texts(&taught), ["Hyprland"]);
        let (tell, _) = taught.heard("pc", &has(&["Yappr", "Hyprland"]));
        assert_eq!(tell, [unteach("Yappr")]);
        taught.heard("pc", &has(&["Hyprland"]));
        // The TV was off for a while.
        let (tell, _) = taught.heard("tv", &has(&["Yappr"]));
        assert_eq!(tell, [unteach("Yappr")]);
        taught.heard("tv", &has(&[]));
        assert!(taught.saved.deleted.is_empty());
        // Someone adds it again there.
        assert!(taught.heard("tv", &has(&["Yappr"])).0.is_empty());
        assert_eq!(texts(&taught), ["Hyprland", "Yappr"]);
    }

    #[test]
    fn what_is_deleted_on_the_computer_is_gone_here_too() {
        let mut taught = nothing();
        taught.add("Yappr");
        taught.heard("pc", &has(&["Yappr"]));
        let (tell, new) = taught.heard("pc", &has(&[]));
        assert!(tell.is_empty() && new);
        assert!(taught.all().is_empty());
    }

    #[test]
    fn a_list_that_was_cut_off_deletes_nothing() {
        let mut taught = nothing();
        taught.add("Yappr");
        taught.heard("pc", &has(&["Yappr"]));
        let many: Vec<String> = (0..WORDS_AT_MOST).map(|n| format!("word{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(taught.heard("pc", &has(&many)).0.is_empty());
        assert!(texts(&taught).contains(&"Yappr".to_owned()));
    }

    #[test]
    fn older_computers_are_left_alone() {
        let mut taught = nothing();
        taught.add("Yappr");
        assert_eq!(taught.heard("old", &Status::default()), (Vec::new(), false));
    }

    #[test]
    fn a_forgotten_computer_takes_its_words_along() {
        let mut taught = nothing();
        taught.add("Yappr");
        taught.heard("pc", &has(&["Yappr", "Hyprland"]));
        assert!(taught.forget("pc"));
        assert_eq!(texts(&taught), ["Yappr"]);
        assert!(!taught.forget("pc"));
    }
}
