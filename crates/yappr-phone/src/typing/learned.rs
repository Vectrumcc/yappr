//! What the keyboard learned from the one who types: their own words and which
//! word they write after which. It stays on this phone.

use super::words::Words;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use yappr_link::files::write_private;

const FILE: &str = "learned.json";
const MOST_WORDS: usize = 5_000;
const MOST_PAIRS: usize = 20_000;
const MOST_APPS: usize = 200;
/// As often a new word has to be typed until it counts as one. The first times
/// it could be a slip.
const ENOUGH: u32 = 3;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    times: u32,
    /// On [`Saved::clock`].
    last: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Counts what was learned. It says what is oldest without saying when.
    clock: u64,
    words: HashMap<String, Seen>,
    /// The word before, in small letters, then the one after it.
    pairs: HashMap<String, HashMap<String, Seen>>,
    /// In small letters.
    never: HashSet<String>,
    /// The language of the last text in each app.
    apps: HashMap<String, Spoken>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Spoken {
    language: String,
    last: u64,
}

pub struct Learned {
    file: PathBuf,
    saved: Saved,
    /// Those of the words that count, to search in.
    words: Arc<Words>,
    never: Arc<HashSet<String>>,
    /// Those someone added on purpose, see `taught.rs`. They're saved there.
    taught: Arc<Vec<String>>,
    changed: bool,
}

/// They count more than what was only typed a few times.
const TAUGHT: u8 = 160;

/// As common as a word of the list would be. The own ones are likely.
fn common(seen: Seen) -> u8 {
    (105 + seen.times.min(20) * 3) as u8
}

/// Forgets the rarest and oldest until a tenth is free.
fn make_room<K: Clone + Eq + std::hash::Hash>(
    all: impl Iterator<Item = (K, Seen)>,
    most: usize,
) -> Vec<K> {
    let mut all: Vec<_> = all.collect();
    if all.len() <= most {
        return Vec::new();
    }
    all.sort_by_key(|(_, seen)| (seen.times.min(ENOUGH), seen.last));
    let too_many = all.len() - most * 9 / 10;
    all.into_iter().take(too_many).map(|(k, _)| k).collect()
}

impl Learned {
    pub fn load(dir: &Path) -> Self {
        let file = dir.join(FILE);
        let saved = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                // The reason could quote a word.
                log::error!("what the keyboard learned is damaged");
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        let mut learned = Self {
            file,
            saved,
            words: Default::default(),
            never: Default::default(),
            taught: Arc::default(),
            changed: false,
        };
        learned.rebuild();
        learned
    }

    fn rebuild(&mut self) {
        let words = self.saved.words.iter().filter(|(_, s)| s.times >= ENOUGH);
        let words = words.map(|(word, seen)| (word.as_str(), common(*seen), false));
        let taught = self.taught.iter().map(|w| (w.as_str(), TAUGHT, false));
        self.words = Arc::new(Words::new(taught.chain(words)));
        self.never = Arc::new(self.saved.never.clone());
    }

    pub fn words(&self) -> &Arc<Words> {
        &self.words
    }

    /// Those with a space in them can't be typed as one word.
    pub fn set_taught(&mut self, mut words: Vec<String>) {
        words.retain(|w| !w.contains(' '));
        self.taught = Arc::new(words);
        self.rebuild();
    }

    pub fn taught(&self) -> &Arc<Vec<String>> {
        &self.taught
    }

    /// Someone wants to see this word after all.
    pub fn allow(&mut self, word: &str) {
        if self.saved.never.remove(&word.to_lowercase()) {
            self.changed = true;
            self.rebuild();
        }
    }

    /// In small letters.
    pub fn never_suggested(&self) -> &Arc<HashSet<String>> {
        &self.never
    }

    /// Forgets a word and never suggests it again, wherever it's from. Typing it
    /// often enough brings an own one back.
    pub fn never(&mut self, word: &str) {
        let small = word.to_lowercase();
        self.changed = true;
        self.saved.words.retain(|w, _| w.to_lowercase() != small);
        self.saved.pairs.remove(&small);
        for after in self.saved.pairs.values_mut() {
            after.retain(|w, _| w.to_lowercase() != small);
        }
        self.saved.pairs.retain(|_, after| !after.is_empty());
        self.saved.never.insert(small);
        self.rebuild();
    }

    pub fn is_empty(&self) -> bool {
        self.saved.words.is_empty()
            && self.saved.pairs.is_empty()
            && self.saved.never.is_empty()
            && self.saved.apps.is_empty()
    }

    fn tick(&mut self) -> u64 {
        self.changed = true;
        self.saved.clock += 1;
        self.saved.clock
    }

    /// A word that isn't in the list. `sure` if its owner insisted on it.
    pub fn word(&mut self, word: &str, sure: bool) {
        let last = self.tick();
        let seen = self.saved.words.entry(word.to_owned()).or_default();
        let before = seen.times;
        seen.times = (seen.times + 1).max(if sure { ENOUGH } else { 0 });
        seen.last = last;
        let counts = before < ENOUGH && seen.times >= ENOUGH;
        if counts {
            self.saved.never.remove(&word.to_lowercase());
        }
        let words = self.saved.words.iter().map(|(w, s)| (w.clone(), *s));
        let old = make_room(words, MOST_WORDS);
        for word in &old {
            self.saved.words.remove(word);
        }
        if counts || !old.is_empty() {
            self.rebuild();
        }
    }

    pub fn pair(&mut self, before: &str, word: &str) {
        let last = self.tick();
        let after = self.saved.pairs.entry(before.to_lowercase()).or_default();
        let seen = after.entry(word.to_owned()).or_default();
        seen.times += 1;
        seen.last = last;
        if self.saved.pairs.values().map(HashMap::len).sum::<usize>() > MOST_PAIRS {
            let all = self.saved.pairs.iter().flat_map(|(before, after)| {
                after
                    .iter()
                    .map(move |(word, seen)| ((before.clone(), word.clone()), *seen))
            });
            for (before, word) in make_room(all, MOST_PAIRS) {
                if let Some(after) = self.saved.pairs.get_mut(&before) {
                    after.remove(&word);
                }
            }
            self.saved.pairs.retain(|_, after| !after.is_empty());
        }
    }

    /// The last text in this app was in this language.
    pub fn speaks(&mut self, app: &str, language: &str) {
        if app.is_empty() || self.spoken(app) == Some(language) {
            return;
        }
        let last = self.tick();
        let language = language.to_owned();
        let apps = &mut self.saved.apps;
        apps.insert(app.to_owned(), Spoken { language, last });
        if apps.len() > MOST_APPS {
            let oldest = apps.iter().min_by_key(|(_, s)| s.last);
            if let Some(oldest) = oldest.map(|(app, _)| app.clone()) {
                apps.remove(&oldest);
            }
        }
    }

    pub fn spoken(&self, app: &str) -> Option<&str> {
        self.saved.apps.get(app).map(|s| s.language.as_str())
    }

    /// What usually comes after this word, the most common first.
    pub fn after(&self, before: &str) -> Vec<&str> {
        let Some(after) = self.saved.pairs.get(&before.to_lowercase()) else {
            return Vec::new();
        };
        let mut words: Vec<_> = after.iter().collect();
        words.sort_by_key(|(_, seen)| std::cmp::Reverse((seen.times, seen.last)));
        words.into_iter().map(|(word, _)| word.as_str()).collect()
    }

    /// How often one came after the other.
    pub fn times(&self, before: &str, word: &str) -> u32 {
        let after = self.saved.pairs.get(&before.to_lowercase());
        after.and_then(|a| a.get(word)).map_or(0, |s| s.times)
    }

    pub fn forget_all(&mut self) -> Result<()> {
        self.saved = Saved::default();
        self.changed = false;
        self.rebuild();
        match fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// What has to be written, if anything is new.
    pub fn unsaved(&mut self) -> Option<Vec<u8>> {
        std::mem::take(&mut self.changed)
            .then(|| serde_json::to_vec(&self.saved).ok())
            .flatten()
    }

    pub fn file(&self) -> &Path {
        &self.file
    }
}

pub fn write(file: &Path, bytes: &[u8]) {
    if let Err(e) = write_private(file, bytes) {
        log::error!("{e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nothing() -> Learned {
        Learned::load(Path::new("/nowhere"))
    }

    #[test]
    fn a_word_counts_after_a_few_times_or_when_someone_is_sure() {
        let mut learned = nothing();
        learned.word("Yappr", false);
        learned.word("Yappr", false);
        assert_eq!(learned.words().spellings("yappr").count(), 0);
        learned.word("Yappr", false);
        assert_eq!(learned.words().spellings("yappr").count(), 1);
        learned.word("Joni", true);
        assert_eq!(learned.words().spellings("joni").count(), 1);
    }

    #[test]
    fn the_usual_next_word_comes_first() {
        let mut learned = nothing();
        for word in ["evening", "morning", "morning"] {
            learned.pair("Good", word);
        }
        assert_eq!(learned.after("good"), ["morning", "evening"]);
        assert!(learned.after("bad").is_empty());
    }

    #[test]
    fn a_word_nobody_wants_is_gone_until_its_typed_again() {
        let mut learned = nothing();
        learned.word("Wprld", true);
        learned.pair("the", "Wprld");
        learned.never("wprld");
        assert_eq!(learned.words().spellings("wprld").count(), 0);
        assert!(learned.after("the").is_empty());
        assert!(learned.never_suggested().contains("wprld"));
        for _ in 0..ENOUGH {
            learned.word("Wprld", false);
        }
        assert_eq!(learned.words().spellings("wprld").count(), 1);
        assert!(learned.never_suggested().is_empty());
    }

    #[test]
    fn it_never_grows_without_end() {
        let mut learned = nothing();
        learned.word("mine", true);
        for number in 0..MOST_WORDS + 50 {
            learned.word(&format!("w{number}"), false);
        }
        assert!(learned.saved.words.len() <= MOST_WORDS);
        assert!(learned.saved.words.contains_key("mine"));
    }
}
