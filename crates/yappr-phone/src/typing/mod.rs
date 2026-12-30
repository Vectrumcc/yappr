//! The keyboard's typing: which keys there are, what a press does to the text,
//! what is suggested and corrected, and what is learned from it. Kotlin only
//! draws the keys and does the [`Edit`]s.
//!
//! It has nothing to do with the connections in [`crate::Phone`] and doesn't
//! wait for them. Nothing typed is ever logged.

pub mod field;
pub mod glide;
pub mod guess;
pub mod layout;
pub mod learned;
mod typist;
pub mod words;

use field::Field;
use layout::{Language, Layout, Page, Point};
use learned::Learned;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
pub use typist::Press;
use typist::Typist;
use words::Words;

/// What can be changed about the keyboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardSettings {
    /// Empty until the phone's own languages are known, see
    /// [`KeyboardSettings::speak`].
    pub languages: Vec<String>,
    /// The one of them that is on the keys now.
    pub language: Option<String>,
    pub correct: bool,
    pub learn: bool,
    pub number_row: bool,
}

impl Default for KeyboardSettings {
    fn default() -> Self {
        Self {
            languages: Vec::new(),
            language: None,
            correct: true,
            learn: true,
            number_row: false,
        }
    }
}

impl KeyboardSettings {
    /// Takes over the phone's languages, if nobody chose any yet.
    pub fn speak(&mut self, phone: &[String]) {
        if self.languages.is_empty() {
            for language in phone.iter().filter_map(|c| Language::from_code(c)) {
                let code = language.code().to_owned();
                if !self.languages.contains(&code) {
                    self.languages.push(code);
                }
            }
        }
        if self.languages.is_empty() {
            self.languages.push(Language::English.code().to_owned());
        }
    }

    fn known(&self) -> Vec<Language> {
        let languages = self.languages.iter();
        languages.filter_map(|c| Language::from_code(c)).collect()
    }

    pub fn current(&self) -> Language {
        let known = self.known();
        let wanted = self.language.as_deref().and_then(Language::from_code);
        wanted
            .filter(|w| known.contains(w))
            .or(known.first().copied())
            .unwrap_or(Language::English)
    }

    /// The globe was tapped.
    pub fn next(&mut self) {
        let known = self.known();
        let now = known.iter().position(|&l| l == self.current());
        let next = now.and_then(|n| known.get((n + 1) % known.len()));
        self.language = next.map(|l| l.code().to_owned());
    }
}

/// What to do to the text field, one after another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Edit {
    /// The word that is being written is this now.
    Compose { text: String },
    /// This replaces the word that is being written, and is final.
    Commit { text: String },
    /// The word that is being written stays as it is, and is final. Android may
    /// have done that already, and then this changes nothing.
    Finish,
    /// So many of Java's characters before the cursor go away.
    Delete { count: usize },
    /// What the delete key of a real keyboard does.
    Backspace,
    /// So many characters before the cursor are being written again.
    Resume { count: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shift {
    #[default]
    Off,
    Once,
    Lock,
}

/// What a press led to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Now {
    pub edits: Vec<Edit>,
    pub shift: Shift,
    /// Whether a word is being written.
    pub writing: bool,
    /// Suggestions with another number are old.
    pub number: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Word,
    /// Exactly what was typed. Tapping it keeps it.
    Typed,
    /// What space will make of it.
    Correction,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub text: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Suggestions {
    pub words: Vec<Suggestion>,
    pub number: u64,
}

struct Inner {
    typist: Typist,
    learned: Learned,
}

/// Shared by everything that types. Looking for words doesn't block it.
pub struct Typing {
    inner: Mutex<Inner>,
    /// Held while the file is written, so that keys don't wait for the disk.
    file: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Typing {
    pub fn open(dir: &Path) -> Self {
        Self {
            inner: Mutex::new(Inner {
                typist: Typist::default(),
                learned: Learned::load(dir),
            }),
            file: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    /// Someone goes into a text field. The `text` is that before the cursor.
    pub fn begin(&self, field: Field, settings: &KeyboardSettings, text: &str) -> Now {
        let mut inner = self.lock();
        inner.typist.begin(field, settings, text);
        inner.typist.now(Vec::new())
    }

    /// The list for the language on the keys, as `scripts/words.py` writes it.
    pub fn read_words(&self, language: Language, list: &str) {
        let words = Arc::new(Words::read(list));
        self.lock().typist.set_words(language, words);
    }

    /// The language whose list is still missing.
    pub fn needs_words(&self) -> Option<Language> {
        self.lock().typist.needs_words()
    }

    /// A key was pressed. `text` is that before the cursor, if the field said
    /// it, `time` in milliseconds.
    pub fn press(&self, press: Press, text: Option<&str>, time: u64) -> Now {
        let inner = &mut *self.lock();
        let edits = inner.typist.press(press, text, time, &mut inner.learned);
        inner.typist.now(edits)
    }

    /// Someone tapped a suggestion.
    pub fn pick(&self, word: &str, text: Option<&str>) -> Now {
        let inner = &mut *self.lock();
        let edits = inner.typist.pick(word, text, &mut inner.learned);
        inner.typist.now(edits)
    }

    /// A finger glided over the letters.
    pub fn glide(&self, path: &[Point], text: Option<&str>) -> Now {
        let asked = self.lock().typist.asked(&[]);
        let learned = self.lock().learned.words().clone();
        // Without the lock, since this takes longest of all.
        let found = asked.glided(path, &learned);
        let inner = &mut *self.lock();
        let edits = inner.typist.glided(found, text, &mut inner.learned);
        inner.typist.now(edits)
    }

    /// The cursor is somewhere else now. If `resume`, the word it's behind is
    /// written again.
    pub fn moved(&self, before: &str, after: &str, resume: bool) -> Now {
        let mut inner = self.lock();
        let edits = inner.typist.moved(before, after, resume);
        inner.typist.now(edits)
    }

    /// Something was spoken. It never waits for the text field.
    pub fn insert(&self, text: &str) -> Now {
        let mut inner = self.lock();
        let edits = inner.typist.insert(text);
        inner.typist.now(edits)
    }

    /// Leaves the word that is being written as it is, for something that comes
    /// from elsewhere.
    pub fn finish(&self) -> Now {
        let mut inner = self.lock();
        let edits = inner.typist.finish();
        inner.typist.now(edits)
    }

    /// What is above the keys. It may take a few milliseconds.
    pub fn suggestions(&self) -> Suggestions {
        let (asked, learned) = {
            let inner = self.lock();
            let after = inner.typist.word_before();
            let after = after.map_or(Vec::new(), |w| {
                let after = inner.learned.after(w).into_iter().take(12);
                after
                    .map(|w2| (w2.to_owned(), inner.learned.times(w, w2)))
                    .collect()
            });
            (inner.typist.asked(&after), inner.learned.words().clone())
        };
        let guess = asked.guess(&learned);
        self.lock().typist.set_guess(guess)
    }

    pub fn has_learned(&self) -> bool {
        !self.lock().learned.is_empty()
    }

    pub fn forget(&self) -> anyhow::Result<()> {
        let _file = lock(&self.file);
        self.lock().learned.forget_all()
    }

    /// Writes down what was learned. It waits for the disk.
    pub fn save(&self) {
        // Forgetting waits for this too, or it would be undone.
        let _file = lock(&self.file);
        let unsaved = {
            let mut inner = self.lock();
            let bytes = inner.learned.unsaved();
            bytes.map(|b| (inner.learned.file().to_owned(), b))
        };
        if let Some((file, bytes)) = unsaved {
            learned::write(&file, &bytes);
        }
    }
}

/// The keys for a field.
pub fn keys(field: Field, page: Page, settings: &KeyboardSettings) -> Layout {
    layout::layout(
        settings.current(),
        field.kind,
        page,
        settings.number_row,
        settings.known().len() > 1,
    )
}
