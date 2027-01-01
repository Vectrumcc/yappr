//! The keyboard's typing: which keys there are, what a press does to the text,
//! what is suggested and corrected, and what is learned from it. Kotlin only
//! draws the keys and does the [`Edit`]s.
//!
//! It has nothing to do with the connections in [`crate::Phone`] and doesn't
//! wait for them. Nothing typed is ever logged.

pub mod clips;
pub mod emoji;
pub mod field;
pub mod glide;
pub mod guess;
pub mod languages;
pub mod layout;
pub mod learned;
pub mod pairs;
pub mod sounds;
pub mod tongue;
mod typist;
pub mod words;

use clips::{Clip, Clips};
use emoji::Emoji;
use field::Field;
use layout::{Language, Layout, Page, Point};
use learned::Learned;
use pairs::Pairs;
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
    /// All the languages count, whichever is on the keys. Otherwise only that
    /// one does, also for speaking.
    pub together: bool,
    pub correct: bool,
    pub learn: bool,
    pub number_row: bool,
    /// Suggest one that fits the word.
    pub emoji: bool,
    pub size: Size,
    pub vibration: Vibration,
    /// The keys are narrow, for the thumb of this hand.
    pub one_handed: bool,
    pub hand: Hand,
    /// Keep what was copied, for a while.
    pub clipboard: bool,
    pub shortcuts: Vec<Shortcut>,
}

/// How high the keys are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Size {
    Small,
    #[default]
    Normal,
    Large,
}

/// What a finger feels with each key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Vibration {
    Off,
    /// Whatever the phone does for other keyboards.
    #[default]
    Phone,
    Light,
    Strong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hand {
    Left,
    #[default]
    Right,
}

/// A few letters that stand for more, such as mfg.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcut {
    pub from: String,
    pub to: String,
}

impl Default for KeyboardSettings {
    fn default() -> Self {
        Self {
            languages: Vec::new(),
            language: None,
            together: true,
            correct: true,
            learn: true,
            number_row: false,
            emoji: true,
            size: Size::default(),
            vibration: Vibration::default(),
            one_handed: false,
            hand: Hand::default(),
            clipboard: false,
            shortcuts: Vec::new(),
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

    /// Whose words count, the one on the keys first.
    pub fn read(&self) -> Vec<Language> {
        let current = self.current();
        let others = self.known().into_iter().filter(|&l| l != current);
        let others = others.filter(|_| self.together);
        std::iter::once(current).chain(others).collect()
    }

    /// Takes over what is only changed on the keyboard itself. The screens may
    /// still show what was there before.
    pub fn keep_from(&mut self, keyboard: &Self) {
        self.language.clone_from(&keyboard.language);
        self.together = keyboard.together;
        self.one_handed = keyboard.one_handed;
        self.hand = keyboard.hand;
    }

    /// What the globe offers: each language alone, then all of them.
    pub fn choices(&self) -> Vec<Choice> {
        let known = self.known();
        let current = self.current();
        let alone = known.iter().map(|&l| Choice {
            code: l.code().to_owned(),
            name: l.name().to_owned(),
            keys: l.keys(),
            chosen: !self.together && l == current,
        });
        // Named as on the space bar.
        let others = known.iter().filter(|&&l| l != current);
        let all: Vec<_> = std::iter::once(&current).chain(others).copied().collect();
        let all = Choice {
            code: String::new(),
            name: layout::names(&all),
            keys: current.keys(),
            chosen: self.together,
        };
        alone.chain([all]).collect()
    }

    /// Someone chose the one with this code. Without one it's all of them, and
    /// the keys stay as they are.
    pub fn choose(&mut self, code: &str) {
        match Language::from_code(code) {
            Some(language) => {
                self.language = Some(language.code().to_owned());
                self.together = false;
            }
            None => self.together = true,
        }
    }

    /// What someone speaks into the keyboard. `all` is what they speak in
    /// general, where none means any.
    pub fn spoken(&self, all: &[String]) -> Vec<String> {
        let known = self.known();
        if known.len() < 2 {
            // Nobody chose that one for speaking. There may be no keys for what
            // they speak.
            return listen_for(all);
        }
        if !self.together {
            return vec![self.current().code().to_owned()];
        }
        let mut all = all.to_vec();
        for code in known.iter().map(|l| l.code()) {
            if !all.iter().any(|c| c == code) {
                all.push(code.to_owned());
            }
        }
        all
    }
}

/// As on the desktop: someone with one language gets whatever they speak.
pub fn listen_for(languages: &[String]) -> Vec<String> {
    match languages {
        [_] => Vec::new(),
        several => several.to_vec(),
    }
}

/// One line of what the globe shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    /// Empty for all languages.
    pub code: String,
    pub name: String,
    pub keys: &'static str,
    pub chosen: bool,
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
    /// So many of Java's characters before the cursor go away, and so many
    /// `after` it.
    Delete { count: usize, after: usize },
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
    /// The same, but someone's own shortcut stands for it.
    Shortcut,
    Emoji,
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

/// A file from the folder `words`, which the app has inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Words(Language),
    /// Which word follows which. It needs the words first.
    Pairs(Language),
    Emoji(Language),
}

impl List {
    pub fn file(self) -> String {
        match self {
            Self::Words(language) => format!("{}.txt", language.code()),
            Self::Pairs(language) => format!("pairs-{}.txt", language.code()),
            Self::Emoji(language) => format!("emoji-{}.txt", language.code()),
        }
    }

    pub fn from_file(name: &str) -> Option<Self> {
        let name = name.strip_suffix(".txt")?;
        match name.split_once('-') {
            Some(("emoji", code)) => Language::from_code(code).map(Self::Emoji),
            Some(("pairs", code)) => Language::from_code(code).map(Self::Pairs),
            _ => Language::from_code(name).map(Self::Words),
        }
    }
}

struct Inner {
    typist: Typist,
    learned: Learned,
    /// Those of the languages the keyboard has.
    languages: Vec<Language>,
    suggest_emoji: bool,
    emoji: Vec<(Language, Arc<Emoji>)>,
}

impl Inner {
    fn needs_emoji(&self) -> Option<List> {
        let there = |l: &&Language| self.emoji.iter().any(|(e, _)| e == *l);
        let missing = self.languages.iter().find(|l| !there(l));
        missing.map(|&l| List::Emoji(l))
    }

    /// One for the word that is being written, or for the one just before.
    fn emoji(&self) -> Option<Suggestion> {
        let word = self.typist.subject().filter(|_| self.suggest_emoji)?;
        let sign = self.emoji.iter().find_map(|(_, e)| e.for_word(&word))?;
        Some(Suggestion {
            text: sign.to_owned(),
            kind: Kind::Emoji,
        })
    }
}

/// Shared by everything that types. Looking for words doesn't block it.
pub struct Typing {
    inner: Mutex<Inner>,
    clips: Mutex<Clips>,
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
                languages: Vec::new(),
                suggest_emoji: true,
                emoji: Vec::new(),
            }),
            clips: Mutex::new(Clips::load(dir)),
            file: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    /// What comes next is typed in this app. The language of the last text there
    /// is the likeliest.
    pub fn goes_into(&self, app: &str) {
        self.lock().typist.goes_into(app);
    }

    /// Someone goes into a text field. The `text` is that before the cursor.
    pub fn begin(&self, field: Field, settings: &KeyboardSettings, text: &str) -> Now {
        let mut inner = self.lock();
        let inner = &mut *inner;
        inner
            .typist
            .begin(field, settings, text, &mut inner.learned);
        inner.languages = settings.known();
        let languages = &inner.languages;
        inner.emoji.retain(|(l, _)| languages.contains(l));
        inner.suggest_emoji = settings.emoji;
        if !settings.clipboard {
            lock(&self.clips).forget_recent();
        }
        inner.typist.now(Vec::new())
    }

    /// A list as `scripts/words.py` writes it.
    pub fn read(&self, list: List, text: &str) {
        match list {
            List::Words(language) => {
                let words = Arc::new(Words::read(text));
                // Now, since nobody waits for it here.
                words.letters();
                self.lock().typist.set_words(language, words);
            }
            List::Pairs(language) => {
                let Some(words) = self.lock().typist.words(language) else {
                    return;
                };
                let pairs = Arc::new(Pairs::read(text, &words));
                self.lock().typist.set_pairs(language, pairs);
            }
            List::Emoji(language) => {
                let emoji = Arc::new(Emoji::read(text));
                let mut inner = self.lock();
                inner.emoji.retain(|(l, _)| *l != language);
                inner.emoji.push((language, emoji));
            }
        }
    }

    /// The list that is still missing to suggest something.
    pub fn needs(&self) -> Option<List> {
        let inner = self.lock();
        let words = inner.typist.needs();
        let emoji = || {
            let wanted = inner.suggest_emoji && inner.typist.suggests();
            inner.needs_emoji().filter(|_| wanted)
        };
        words.or_else(emoji)
    }

    /// The one that is still missing to look for emoji.
    pub fn needs_emoji(&self) -> Option<List> {
        self.lock().needs_emoji()
    }

    pub fn search_emoji(&self, query: &str) -> Vec<String> {
        let emoji = self.lock().emoji.clone();
        let lists: Vec<_> = emoji.into_iter().map(|(_, list)| list).collect();
        emoji::search(&lists, query)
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
        let (asked, learned) = {
            let inner = self.lock();
            let asked = inner.typist.asked(&[], inner.learned.never_suggested());
            (asked, inner.learned.words().clone())
        };
        // Without the lock, since this takes longest of all.
        let found = asked.glided(path, &learned);
        let inner = &mut *self.lock();
        let edits = inner.typist.glided(found, text, &mut inner.learned);
        inner.typist.now(edits)
    }

    /// The cursor is somewhere else now. If `resume`, the word it's behind is
    /// written again. A word may be `selected`.
    pub fn moved(&self, before: &str, selected: &str, after: &str, resume: bool) -> Now {
        let mut inner = self.lock();
        let edits = inner.typist.moved(before, selected, after, resume);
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
        let (asked, learned, taught) = {
            let inner = self.lock();
            let after = inner.typist.word_before();
            let after = after.map_or(Vec::new(), |w| {
                let after = inner.learned.after(w).into_iter().take(12);
                after
                    .map(|w2| (w2.to_owned(), inner.learned.times(w, w2)))
                    .collect()
            });
            let asked = inner.typist.asked(&after, inner.learned.never_suggested());
            let learned = &inner.learned;
            (asked, learned.words().clone(), learned.taught().clone())
        };
        let guess = asked.guess(&learned, &taught);
        let mut inner = self.lock();
        let mut found = inner.typist.set_guess(guess);
        // It comes after the words, so that they stay where they are.
        found.words.extend(inner.emoji());
        found
    }

    /// The words someone added on purpose.
    pub fn set_taught(&self, words: Vec<String>) {
        let inner = &mut *self.lock();
        inner.learned.set_taught(words);
    }

    /// Someone added this word, so they do want to see it.
    pub fn allow(&self, word: &str) {
        self.lock().learned.allow(word);
    }

    /// Someone doesn't want to see this word above the keys again.
    pub fn never_suggest(&self, word: &str) -> Now {
        let inner = &mut *self.lock();
        inner.learned.never(word);
        inner.typist.look_again();
        inner.typist.now(Vec::new())
    }

    /// Someone copied this, at `now` in milliseconds. False if it isn't kept.
    pub fn copied(&self, text: &str, now: u64) -> bool {
        lock(&self.clips).copied(text, now)
    }

    pub fn clips(&self, now: u64) -> Vec<Clip> {
        lock(&self.clips).all(now)
    }

    /// It waits for the disk, as [`Typing::delete_clip`] does.
    pub fn pin_clip(&self, text: &str, on: bool, now: u64) {
        lock(&self.clips).pin(text, on, now);
        self.save_clips();
    }

    pub fn delete_clip(&self, text: &str) {
        lock(&self.clips).delete(text);
        self.save_clips();
    }

    fn save_clips(&self) {
        let _file = lock(&self.file);
        let (file, bytes) = lock(&self.clips).to_save();
        learned::write(&file, &bytes);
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

/// How many of Java's characters before the cursor to delete for one word, for
/// two, and so on, as long as there are any.
pub fn words_back(text: &str) -> Vec<usize> {
    let mut rest = text;
    let mut all = Vec::new();
    while !rest.is_empty() {
        let end = rest.trim_end();
        let in_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '’' || c == '_';
        let word = end.ends_with(in_word);
        let same = |c: char| !c.is_whitespace() && in_word(c) == word;
        rest = end.trim_end_matches(same);
        all.push(text[rest.len()..].encode_utf16().count());
    }
    all
}

/// The keys for a field.
pub fn keys(field: Field, page: Page, settings: &KeyboardSettings) -> Layout {
    layout::layout(
        &settings.read(),
        field.kind,
        page,
        settings.number_row,
        settings.known().len() > 1,
    )
}
