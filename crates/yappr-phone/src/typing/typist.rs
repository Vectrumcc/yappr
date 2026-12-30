//! What every press does. It knows the word that is being written and the text
//! before it, and nothing of Android.

use super::{
    Edit, KeyboardSettings, Kind, Now, Shift, Shortcut, Suggestion, Suggestions,
    field::{Capitals, Field},
    glide,
    guess::{self, For, Found, Typed, with_capital, written_like},
    layout::{Language, Places, Point, upper},
    learned::Learned,
    sounds,
    words::Words,
};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

/// Two taps on shift or space within this are a double tap.
const DOUBLE_TAP: u64 = 400;
/// A longer word is none.
const LONGEST: usize = 40;
/// How much less likely a word is in one language when the last one was clearly
/// in another, and how much of that is left for each one before.
const OTHER_LANGUAGE: f32 = 12.;
const FADES: f32 = 0.6;

/// So many spoken texts can still be corrected by how they sound.
const HEARD: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    /// A letter or anything else, in small letters, and where the finger was.
    Type(String, Option<Point>),
    Space,
    Enter,
    Delete,
    Shift,
}

/// What the last space made of a word, until something else happens.
#[derive(Debug, Clone, PartialEq)]
struct Undo {
    typed: String,
    /// With what came after it.
    now: String,
}

/// A spoken word that the cursor went into, or that was selected. It isn't being
/// written, and picking another one replaces it.
#[derive(Debug, Clone, PartialEq)]
struct Around {
    /// The part before the cursor, and that behind it.
    left: String,
    right: String,
    /// The whole word, if it's selected.
    selected: String,
}

impl Around {
    fn word(&self) -> String {
        format!("{}{}{}", self.left, self.selected, self.right)
    }
}

/// What a search found for the word that is being written.
#[derive(Debug, Clone, Default)]
struct Guess {
    number: u64,
    words: Vec<Suggestion>,
    correction: Option<String>,
}

pub struct Typist {
    field: Field,
    language: Language,
    correct: bool,
    learn: bool,
    places: Arc<Places>,
    /// Whose words count, the one on the keys first.
    languages: Vec<Language>,
    words: Vec<(Language, Arc<Words>)>,
    shortcuts: Vec<Shortcut>,
    /// The text before the cursor, without the word that is being written.
    before: String,
    /// Behind the cursor there is a space or a comma already.
    goes_on: bool,
    word: Typed,
    /// It was glided, so it's whole. What comes next begins another one.
    glided: Vec<String>,
    /// The cursor went back into it, and it's as it was.
    untouched: bool,
    around: Option<Around>,
    /// The words of texts that were spoken lately, in small letters. They're
    /// never written down.
    heard: VecDeque<HashSet<String>>,
    shift: Shift,
    shift_at: Option<u64>,
    space_at: Option<u64>,
    /// The space at the end came by itself.
    own_space: bool,
    /// The text at the end was spoken, and what is typed next stands apart.
    spoken: bool,
    undo: Option<Undo>,
    /// The last press deleted something that wasn't being written.
    deleted: bool,
    /// What someone wanted to stay the way it was typed.
    kept: HashSet<String>,
    guess: Option<Guess>,
    number: u64,
}

impl Default for Typist {
    fn default() -> Self {
        Self {
            field: Field::default(),
            language: Language::English,
            correct: true,
            learn: true,
            places: Arc::new(Places::new(Language::English)),
            languages: vec![Language::English],
            words: Vec::new(),
            shortcuts: Vec::new(),
            before: String::new(),
            goes_on: false,
            word: Typed::default(),
            glided: Vec::new(),
            untouched: false,
            around: None,
            heard: VecDeque::new(),
            shift: Shift::Off,
            shift_at: None,
            space_at: None,
            own_space: false,
            spoken: false,
            undo: None,
            deleted: false,
            kept: HashSet::new(),
            guess: None,
            number: 0,
        }
    }
}

fn in_word(letter: char) -> bool {
    letter.is_alphabetic() || letter == '\''
}

/// How Java counts.
fn java_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The word right before the cursor, with nothing but a space after it.
fn last_word(text: &str) -> Option<&str> {
    let text = text.strip_suffix(' ')?;
    let start = text
        .char_indices()
        .rev()
        .take_while(|(_, c)| in_word(*c) || *c == '-')
        .last()?;
    Some(&text[start.0..]).filter(|w| w.chars().any(char::is_alphabetic))
}

/// Whether a sentence begins after this.
fn begins_sentence(before: &str) -> bool {
    let text = before.trim_end();
    let end = text.trim_end_matches(['"', '\'', ')', '“', '”', '’', '»', '«']);
    let line = before[text.len()..].contains('\n');
    line || end.is_empty() || end.ends_with(['.', '!', '?', '…'])
}

/// Whether both are the same text. Only its end may be known.
fn alike(a: &str, b: &str) -> bool {
    let long = a.chars().count().min(b.chars().count()) >= 30;
    a == b || long && (a.ends_with(b) || b.ends_with(a))
}

impl Typist {
    pub fn begin(&mut self, field: Field, settings: &KeyboardSettings, text: &str) {
        let language = settings.current();
        if language != self.language {
            self.language = language;
            self.places = Arc::new(Places::new(language));
        }
        self.languages = settings.read();
        self.words.retain(|(l, _)| settings.read().contains(l));
        self.shortcuts.clone_from(&settings.shortcuts);
        self.field = field;
        self.correct = settings.correct && field.correct;
        self.learn = settings.learn && field.learn;
        self.kept.clear();
        self.shift = Shift::Off;
        self.shift_at = None;
        self.goes_on = false;
        self.start_over(text);
    }

    pub fn set_words(&mut self, language: Language, words: Arc<Words>) {
        self.words.retain(|(l, _)| *l != language);
        self.words.push((language, words));
        // Whoever waits for suggestions still gets them, now with these words.
        self.guess = None;
    }

    /// What was found before no longer counts.
    pub fn look_again(&mut self) {
        self.guess = None;
        self.number += 1;
    }

    pub fn needs_words(&self) -> Option<Language> {
        let there = |l: &Language| self.words.iter().any(|(w, _)| w == l);
        let missing = self.languages.iter().find(|l| !there(l));
        missing.copied().filter(|_| self.field.suggest)
    }

    /// The lists, the one of the language that is likely being written first,
    /// with how much less likely each is than that.
    fn lists(&self) -> Vec<List> {
        let mut lists: Vec<(f32, List)> = self
            .languages
            .iter()
            .filter_map(|l| self.words.iter().find(|(w, _)| w == l))
            .map(|(language, words)| List {
                language: *language,
                words: words.clone(),
                less: 0.,
            })
            .map(|list| (0., list))
            .collect();
        if lists.len() < 2 {
            return lists.into_iter().map(|(_, list)| list).collect();
        }
        let mut says = OTHER_LANGUAGE;
        let last = self.before.split(|c: char| !in_word(c)).rev();
        for word in last.filter(|w| !w.is_empty()).take(8) {
            let known: Vec<bool> = lists.iter().map(|(_, l)| knows(&l.words, word)).collect();
            // Words of both say nothing.
            if known.iter().filter(|k| **k).count() == 1 {
                let only = lists.iter_mut().zip(known).find(|(_, known)| *known);
                only.into_iter().for_each(|((all, _), _)| *all += says);
                says *= FADES;
            }
        }
        // The one on the keys stays first if there's no reason against it.
        lists.sort_by(|a, b| b.0.total_cmp(&a.0));
        let most = lists[0].0;
        lists
            .into_iter()
            .enumerate()
            .map(|(at, (all, list))| List {
                less: match at {
                    0 => 0.,
                    _ => 4. + most - all,
                },
                ..list
            })
            .collect()
    }

    /// What someone's own shortcut stands for.
    fn shortcut(&self) -> Option<String> {
        let typed = self.word.text();
        if self.untouched || !self.glided.is_empty() || self.kept.contains(&typed) {
            return None;
        }
        let small = typed.to_lowercase();
        let meant = |s: &&Shortcut| !small.is_empty() && s.from.to_lowercase() == small;
        let to = &self.shortcuts.iter().find(meant)?.to;
        // At the beginning of a sentence the capital came by itself.
        let capital =
            typed.starts_with(char::is_uppercase) && self.field.capitals != Capitals::None;
        Some(if capital {
            with_capital(to)
        } else {
            to.clone()
        })
    }

    /// Nothing is being written, and this is before the cursor.
    fn start_over(&mut self, text: &str) {
        text.clone_into(&mut self.before);
        self.word = Typed::default();
        self.glided.clear();
        self.untouched = false;
        self.undo = None;
        self.deleted = false;
        self.own_space = false;
        self.spoken = false;
        self.space_at = None;
        self.settle();
    }

    pub fn now(&self, edits: Vec<Edit>) -> Now {
        Now {
            edits,
            shift: self.shift,
            writing: !self.word.letters.is_empty(),
            number: self.number,
        }
    }

    /// After each change: whether the next letter is a capital by itself.
    fn settle(&mut self) {
        self.number += 1;
        self.guess = None;
        self.around = None;
        if self.shift == Shift::Lock {
            return;
        }
        let word = !self.word.letters.is_empty();
        let text = self.before.trim_end();
        let open = text.len() < self.before.len() || text.is_empty() || self.spoken;
        let capital = match self.field.capitals {
            Capitals::None => false,
            Capitals::All => true,
            Capitals::Words => !word && open,
            Capitals::Sentences => !word && open && begins_sentence(&self.before),
        };
        self.shift = if capital { Shift::Once } else { Shift::Off };
    }

    /// The text field says what is before the cursor, with the word that is
    /// being written. If it doesn't answer, it's what was there last.
    fn look(&mut self, text: Option<&str>) {
        let Some(text) = text else {
            return;
        };
        let word = self.word.text();
        text.strip_suffix(word.as_str())
            .unwrap_or(text)
            .clone_into(&mut self.before);
    }

    fn commit(&mut self, text: String) -> Edit {
        self.before.push_str(&text);
        self.word = Typed::default();
        self.glided.clear();
        self.untouched = false;
        Edit::Commit { text }
    }

    fn delete(&mut self, text: &str) -> Edit {
        let left = self.before.strip_suffix(text).map_or(0, str::len);
        self.before.truncate(left);
        Edit::Delete {
            count: java_length(text),
            after: 0,
        }
    }

    fn compose(&self) -> Edit {
        Edit::Compose {
            text: self.word.text(),
        }
    }

    pub fn press(
        &mut self,
        press: Press,
        text: Option<&str>,
        time: u64,
        learned: &mut Learned,
    ) -> Vec<Edit> {
        if press == Press::Shift {
            let last = self.shift_at.replace(time);
            let twice = last.is_some_and(|t| time.saturating_sub(t) < DOUBLE_TAP);
            self.shift = match self.shift {
                Shift::Lock => Shift::Off,
                _ if twice => Shift::Lock,
                Shift::Once => Shift::Off,
                Shift::Off => Shift::Once,
            };
            return Vec::new();
        }
        self.shift_at = None;
        self.look(text);
        self.deleted = press == Press::Delete && self.word.letters.is_empty();
        let undo = self.undo.take();
        let space_at = self.space_at.take();
        let own_space = std::mem::take(&mut self.own_space);
        let apart = std::mem::take(&mut self.spoken) && self.field.suggest;
        let edits = match press {
            Press::Type(text, touch) if apart && text.starts_with(char::is_alphabetic) => {
                let space = self.commit(" ".into());
                let mut edits = vec![space];
                edits.extend(self.letter(&text, touch, false, learned));
                edits
            }
            Press::Type(text, touch) => self.letter(&text, touch, own_space, learned),
            Press::Space if !self.word.letters.is_empty() => {
                self.space_at = Some(time);
                vec![self.end_word(" ", learned)]
            }
            // It's there already.
            Press::Space if own_space && self.before.ends_with(' ') => Vec::new(),
            Press::Space => {
                let twice = space_at.is_some_and(|t| time.saturating_sub(t) < DOUBLE_TAP * 2);
                let sentence = self.before.strip_suffix(' ').is_some_and(|t| {
                    t.ends_with(|c: char| c.is_alphanumeric() || ")\"'”“»".contains(c))
                });
                if twice && sentence && self.field.suggest {
                    vec![self.delete(" "), self.commit(". ".into())]
                } else {
                    self.space_at = Some(time);
                    vec![self.commit(" ".into())]
                }
            }
            // Whoever sends a message has read it.
            Press::Enter if !self.word.letters.is_empty() => {
                let word = self.word.text();
                self.remember(&word, false, learned);
                vec![self.commit(word)]
            }
            Press::Enter => Vec::new(),
            Press::Delete => self.backspace(undo, learned),
            Press::Shift => Vec::new(),
        };
        self.settle();
        edits
    }

    fn letter(
        &mut self,
        text: &str,
        touch: Option<Point>,
        own_space: bool,
        learned: &mut Learned,
    ) -> Vec<Edit> {
        let mut letters = text.chars();
        let one = letters.next().filter(|_| letters.next().is_none());
        let writing = !self.word.letters.is_empty() && self.glided.is_empty();
        let letter = one.filter(|&c| {
            self.field.suggest
                && (c.is_alphabetic() || writing && (c == '\'' || c.is_ascii_digit()))
        });
        let Some(letter) = letter else {
            let stop = one.is_some_and(|c| ".,!?;:)".contains(c));
            if !self.word.letters.is_empty() {
                if stop {
                    return vec![self.end_word(text, learned)];
                }
                // Something like and/or or an address is written as it is.
                let word = self.word.text();
                return vec![self.commit(word + text)];
            }
            if stop && own_space && self.before.ends_with(' ') {
                // The space goes behind it.
                let space = self.delete(" ");
                self.own_space = text != ")";
                let after = if self.own_space { " " } else { "" };
                return vec![space, self.commit(format!("{text}{after}"))];
            }
            let text = if self.shift == Shift::Off || one.is_none() {
                text.to_owned()
            } else {
                upper(text)
            };
            return vec![self.commit(text)];
        };
        let mut edits = Vec::new();
        if !self.glided.is_empty() {
            edits.push(self.end_word(" ", learned));
        }
        let letter = match self.shift {
            Shift::Off => letter,
            _ => upper(&letter.to_string()).chars().next().unwrap_or(letter),
        };
        // In the middle of something that isn't a word of ours.
        let inside = self.before.ends_with(|c: char| c.is_alphanumeric());
        if self.word.letters.is_empty() && inside || self.word.letters.len() >= LONGEST {
            let word = self.word.text();
            edits.push(self.commit(format!("{word}{letter}")));
            return edits;
        }
        self.word.push(letter, touch);
        self.untouched = false;
        edits.push(self.compose());
        edits
    }

    fn backspace(&mut self, undo: Option<Undo>, learned: &mut Learned) -> Vec<Edit> {
        // The field doesn't say all of a long text.
        let there = |u: &Undo| self.before.ends_with(&u.now) || alike(&self.before, &u.now);
        if let Some(undo) = undo.filter(there) {
            // They meant what they typed, and always will.
            self.kept.insert(undo.typed.clone());
            let small = undo.typed.to_lowercase();
            let shortcut = self
                .shortcuts
                .iter()
                .any(|s| s.from.to_lowercase() == small);
            if self.learn && !shortcut {
                learned.word(&undo.typed, true);
            }
            let gone = self.delete(&undo.now);
            self.word = Typed::from(undo.typed.as_str());
            return vec![gone, self.compose()];
        }
        if self.word.letters.is_empty() {
            self.before.pop();
            return vec![Edit::Backspace];
        }
        if self.glided.is_empty() {
            self.word.pop();
        } else {
            // It came in one go and leaves in one.
            self.word = Typed::default();
            self.glided.clear();
        }
        self.untouched = false;
        if self.word.letters.is_empty() {
            return vec![self.commit(String::new())];
        }
        vec![self.compose()]
    }

    /// The word is over. This is where it's corrected.
    fn end_word(&mut self, after: &str, learned: &mut Learned) -> Edit {
        let typed = self.word.text();
        let shortcut = self.shortcut();
        let correction = if shortcut.is_some() {
            shortcut
        } else if !self.glided.is_empty() || self.untouched {
            None
        } else if let Some(guess) = self.guess.take().filter(|g| g.number == self.number) {
            guess.correction
        } else {
            // Typed faster than the suggestions came.
            let asked = self.asked(&[], learned.never_suggested());
            asked.correction(learned.words())
        };
        let word = correction.unwrap_or_else(|| typed.clone());
        self.remember(&word, false, learned);
        let now = word.clone() + after;
        self.undo = (word != typed).then(|| Undo {
            typed,
            now: now.clone(),
        });
        self.commit(now)
    }

    fn remember(&self, word: &str, sure: bool, learned: &mut Learned) {
        let letters = word.chars().all(|c| in_word(c) || c == '-');
        if !self.learn || !letters || word.starts_with('\'') || word.ends_with('\'') {
            return;
        }
        let lists = self.lists();
        if lists.is_empty() {
            return;
        }
        // At the beginning of a sentence nobody knows how it's really written.
        let spelled = |words: &Words| {
            let mut all = words.spellings(word).map(|id| words.text(id).to_owned());
            all.find(|s| s == word || with_capital(s) == word)
        };
        let listed = lists.iter().find_map(|l| spelled(&l.words));
        let own = spelled(learned.words());
        let word = listed.as_deref().or(own.as_deref()).unwrap_or(word);
        // In capitals it isn't another word.
        let known = lists.iter().any(|l| knows(&l.words, word));
        if listed.is_none() && word.chars().count() > 1 && !known {
            learned.word(word, sure);
        }
        if let Some(before) = last_word(&self.before) {
            learned.pair(before, word);
        }
    }

    pub fn pick(&mut self, word: &str, text: Option<&str>, learned: &mut Learned) -> Vec<Edit> {
        self.look(text);
        self.undo = None;
        if let Some(around) = self.around.take() {
            return self.replace(&around, word, learned);
        }
        let typed = self.word.text();
        if word == typed {
            self.kept.insert(typed);
        }
        // An emoji is no word to remember.
        if word.chars().any(char::is_alphanumeric) {
            self.remember(word, word == self.word.text(), learned);
        }
        // Next words are offered without having typed a space.
        let inside = self.word.letters.is_empty()
            && self
                .before
                .ends_with(|c: char| !c.is_whitespace() && !"([{\"'„“«".contains(c));
        let space = if inside { " " } else { "" };
        let after = if self.goes_on { "" } else { " " };
        let edit = self.commit(format!("{space}{word}{after}"));
        self.own_space = !self.goes_on;
        self.spoken = false;
        self.space_at = None;
        self.settle();
        vec![edit]
    }

    /// Another word instead of the one that the cursor is in.
    fn replace(&mut self, around: &Around, word: &str, learned: &mut Learned) -> Vec<Edit> {
        // The cursor may have moved on.
        let there = self.before.ends_with(&around.left);
        if !there || word == around.word() {
            self.settle();
            return Vec::new();
        }
        let mut edits = Vec::new();
        if around.selected.is_empty() {
            let left = self.before.len() - around.left.len();
            self.before.truncate(left);
            edits.push(Edit::Delete {
                count: java_length(&around.left),
                after: java_length(&around.right),
            });
        }
        self.remember(word, false, learned);
        edits.push(self.commit(word.to_owned()));
        self.own_space = false;
        self.spoken = false;
        self.space_at = None;
        self.settle();
        edits
    }

    pub fn glided(
        &mut self,
        found: Vec<Found>,
        text: Option<&str>,
        learned: &mut Learned,
    ) -> Vec<Edit> {
        if found.is_empty() || !self.field.suggest {
            return Vec::new();
        }
        self.look(text);
        let mut edits = Vec::new();
        if !self.word.letters.is_empty() {
            edits.push(self.end_word(" ", learned));
        } else if self
            .before
            .ends_with(|c: char| !c.is_whitespace() && !"([{\"'„“«/@#-_".contains(c))
        {
            edits.push(self.commit(" ".into()));
        }
        self.undo = None;
        self.own_space = false;
        self.spoken = false;
        self.space_at = None;
        if !edits.is_empty() && self.shift != Shift::Lock {
            self.settle();
        }
        let mut words: Vec<String> = Vec::new();
        for found in found {
            let word = match self.shift {
                Shift::Off => found.word,
                Shift::Once => with_capital(&found.word),
                Shift::Lock => written_like(&found.word, "AA"),
            };
            if !words.contains(&word) {
                words.push(word);
            }
        }
        words.truncate(3);
        self.word = Typed::from(words[0].as_str());
        self.glided = words;
        edits.push(self.compose());
        self.settle();
        edits
    }

    /// Whether this was in a text that was spoken lately.
    fn was_heard(&self, word: &str) -> bool {
        let small = word.to_lowercase();
        self.heard.iter().any(|text| text.contains(&small))
    }

    /// The spoken word around the cursor, or the one that is selected.
    fn look_around(&self, before: &str, selected: &str, after: &str) -> Option<Around> {
        let start = before.trim_end_matches(in_word).len();
        let end = after.len() - after.trim_start_matches(in_word).len();
        let whole = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let around = if selected.is_empty() {
            Around {
                left: before[start..].to_owned(),
                right: after[..end].to_owned(),
                selected: String::new(),
            }
        } else {
            Around {
                left: String::new(),
                right: String::new(),
                selected: selected.to_owned(),
            }
        };
        let alone = if selected.is_empty() {
            !around.left.is_empty()
                && !around.right.is_empty()
                && whole(before[..start].chars().next_back())
                && whole(after[end..].chars().next())
        } else {
            whole(before.chars().next_back()) && whole(after.chars().next())
        };
        (self.field.suggest && alone && self.was_heard(&around.word())).then_some(around)
    }

    pub fn moved(&mut self, before: &str, selected: &str, after: &str, resume: bool) -> Vec<Edit> {
        self.goes_on =
            after.starts_with(|c: char| c.is_whitespace() && c != '\n' || ".,!?;:)".contains(c));
        // Android also tells about what was just typed.
        let writing = !self.word.letters.is_empty();
        if resume && !writing && !self.deleted && alike(before, &self.before) {
            return Vec::new();
        }
        self.start_over(before);
        self.around = self.look_around(before, selected, after);
        if !resume || !self.field.suggest || after.starts_with(|c: char| c.is_alphanumeric()) {
            return Vec::new();
        }
        let start = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| in_word(*c))
            .last()
            .map_or(before.len(), |(at, _)| at);
        let word = before[start..].trim_start_matches('\'');
        let count = word.chars().count();
        let start = before.len() - word.len();
        // It may begin before what the field told.
        let inside =
            before[..start].ends_with(|c: char| c.is_alphanumeric()) || start == 0 && count > 30;
        if count == 0 || count > LONGEST || inside {
            return Vec::new();
        }
        self.word = Typed::from(word);
        self.untouched = true;
        self.before.truncate(start);
        self.settle();
        vec![Edit::Resume {
            count: java_length(word),
        }]
    }

    pub fn finish(&mut self) -> Vec<Edit> {
        if self.word.letters.is_empty() {
            return Vec::new();
        }
        let word = self.word.text();
        self.undo = None;
        // Not to be written again: whoever closes the keyboard would get it twice.
        self.commit(word);
        self.settle();
        vec![Edit::Finish]
    }

    /// A text that was spoken, after the word that is being written.
    pub fn insert(&mut self, text: &str) -> Vec<Edit> {
        let words = text.split(|c| !in_word(c)).filter(|w| !w.is_empty());
        self.heard.push_back(words.map(str::to_lowercase).collect());
        if self.heard.len() > HEARD {
            self.heard.pop_front();
        }
        let mut edits = self.finish();
        let apart = self
            .before
            .ends_with(|c: char| !c.is_whitespace() && !"([{\"'".contains(c))
            && !text.starts_with(['.', ',', '!', '?', ';', ':', ')']);
        let space = if apart && !text.is_empty() { " " } else { "" };
        edits.push(self.commit(format!("{space}{text}")));
        self.undo = None;
        self.own_space = false;
        self.space_at = None;
        self.spoken = self.before.ends_with(|c: char| !c.is_whitespace());
        self.settle();
        edits
    }

    pub fn suggests(&self) -> bool {
        self.field.suggest
    }

    /// The word that someone thinks of now: the one that is being written, or
    /// that before a single space.
    pub fn subject(&self) -> Option<String> {
        if !self.field.suggest || self.around.is_some() {
            return None;
        }
        if !self.word.letters.is_empty() {
            return Some(self.word.text());
        }
        last_word(&self.before).map(str::to_owned)
    }

    /// The word that was finished before the one that is being written.
    pub fn word_before(&self) -> Option<&str> {
        last_word(&self.before).filter(|_| self.field.suggest)
    }

    /// Everything a search needs, so that nobody waits for it. `after` are words
    /// that often follow the one before, and how often.
    pub fn asked(&self, after: &[(String, u32)], never: &Arc<HashSet<String>>) -> Asked {
        let around = self.around.as_ref().map(Around::word);
        let written = Some(self.word.text()).filter(|w| self.untouched && self.was_heard(w));
        let first = self.around.as_ref().map_or("", |a| &a.left);
        let first = self.before.strip_suffix(first).unwrap_or(&self.before);
        Asked {
            heard: around.or(written),
            first: begins_sentence(first),
            suggest: self.field.suggest,
            correct: self.correct && !self.untouched && !self.kept.contains(&self.word.text()),
            shortcut: self.shortcut(),
            lists: self.lists(),
            never: never.clone(),
            places: self.places.clone(),
            word: self.word.clone(),
            glided: self.glided.clone(),
            capital: self.shift != Shift::Off,
            inside: !self.before.trim_end().is_empty() && self.field.capitals != Capitals::Words,
            after: after
                .iter()
                .filter(|(word, _)| !never.contains(&word.to_lowercase()))
                .cloned()
                .collect(),
            number: self.number,
        }
    }

    /// Keeps what was found, for the next space, if it isn't too late.
    pub fn set_guess(&mut self, (number, words, correction): Guessed) -> Suggestions {
        if number == self.number {
            self.guess = Some(Guess {
                number,
                words: words.clone(),
                correction,
            });
        }
        let words = self.guess.as_ref().map_or(words, |g| g.words.clone());
        Suggestions { words, number }
    }
}

/// The words of a language.
#[derive(Clone)]
struct List {
    language: Language,
    words: Arc<Words>,
    less: f32,
}

type Guessed = (u64, Vec<Suggestion>, Option<String>);

/// A question to the lists of words.
pub struct Asked {
    /// The spoken word that someone went back to. It may have been heard wrong.
    heard: Option<String>,
    /// It's the first of a sentence.
    first: bool,
    suggest: bool,
    correct: bool,
    shortcut: Option<String>,
    /// The likeliest language first.
    lists: Vec<List>,
    never: Arc<HashSet<String>>,
    places: Arc<Places>,
    word: Typed,
    glided: Vec<String>,
    /// The next letter will be one.
    capital: bool,
    /// Not the first word of a text.
    inside: bool,
    after: Vec<(String, u32)>,
    number: u64,
}

/// Whether this is a word the way it's written here.
fn knows(words: &Words, word: &str) -> bool {
    let shouted = word.chars().count() > 1 && !word.chars().any(char::is_lowercase);
    words.spellings(word).any(|id| {
        let known = words.text(id);
        shouted || known == word || with_capital(known) == word
    })
}

impl Asked {
    /// Two words in one, as German likes to do.
    fn is_compound(&self, word: &str) -> bool {
        let german = |l: &&List| l.language == Language::German;
        let Some(List { words: list, .. }) = self.lists.iter().find(german) else {
            return false;
        };
        let common = |part: &str| {
            part.chars().count() > 2 && list.spellings(part).any(|id| list.common(id) >= 60)
        };
        word.char_indices().skip(3).any(|(at, _)| {
            let (first, second) = word.split_at(at);
            common(second) && (common(first) || first.strip_suffix('s').is_some_and(common))
        })
    }

    /// Looks through all lists at once, and leaves out what nobody wants.
    fn all(&self, learned: &Words, look: impl Fn(&Words) -> Vec<Found> + Sync) -> Vec<Found> {
        let look = &look;
        let mut found = std::thread::scope(|scope| {
            let mut lists = self.lists.iter();
            let first = lists.next();
            // One after the other would take twice as long with two languages.
            let others: Vec<_> = lists
                .map(|list| (list, scope.spawn(move || look(&list.words))))
                .collect();
            let mut found = first.map_or(Vec::new(), |list| look(&list.words));
            for (list, others) in others {
                for mut other in others.join().unwrap_or_default() {
                    other.score -= list.less;
                    found.push(other);
                }
            }
            found
        });
        found.extend(look(learned));
        found.retain(|f| !self.never.contains(&f.word.to_lowercase()));
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut seen = HashSet::new();
        found.retain(|f| seen.insert(f.word.clone()));
        found
    }

    fn search(&self, learned: &Words, what: For, most: usize) -> Vec<Found> {
        // Some of them may be unwanted.
        let most = if self.never.is_empty() {
            most
        } else {
            most + 3
        };
        let mut found = self.all(learned, |list| {
            guess::search(list, &self.places, &self.word, what, most)
        });
        for found in &mut found {
            let times = self.after.iter().find(|(w, _)| *w == found.word);
            found.score += times.map_or(0., |(_, t)| 12. + 6. * (*t).min(4) as f32);
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        found
    }

    /// What space will make of the word, if anything.
    pub fn correction(&self, learned: &Words) -> Option<String> {
        self.correct_with(learned, &self.search(learned, For::Whole, 3))
    }

    fn correct_with(&self, learned: &Words, found: &[Found]) -> Option<String> {
        let first = self.lists.first()?;
        let typed = self.word.text();
        let odd = |c: char| c.is_ascii_digit() || c == '-';
        // iPhone and the like are meant.
        let inner =
            typed.chars().skip(1).any(char::is_uppercase) && typed.chars().any(char::is_lowercase);
        if !self.correct || typed.contains(odd) || typed.ends_with('\'') || inner {
            return None;
        }
        let best = found.first()?;
        let word = written_like(&best.word, &typed);
        if word == typed {
            return None;
        }
        if knows(learned, &typed) {
            return None;
        }
        // The same letters, though maybe not the same capitals.
        let same = self.lists.iter().flat_map(|l| {
            let ids = l.words.spellings(&typed);
            ids.map(move |id| (l, id, f32::from(l.words.common(id)) - l.less))
        });
        if let Some((list, id, common)) = same.max_by(|a, b| a.2.total_cmp(&b.2)) {
            // Cant is a word, but hardly anyone means it. Neither fur in the
            // middle of German.
            let gap = f32::from(best.common) - common;
            if common <= 80. && best.cost < 0.35 && gap >= 60. {
                return Some(word);
            }
            // A meeting is written like that in English, but not in German.
            let same = written_like(list.words.text(id), &typed);
            return Some(same).filter(|same| *same != typed && !knows(&list.words, &typed));
        }
        if best.cost < 0.01 {
            return Some(word);
        }
        // With only a letter missing or doubled, it's no compound.
        let made = best.cost > 0.65 && self.is_compound(&typed);
        if typed.chars().count() < 2 || made {
            return None;
        }
        // In the middle of a sentence this is a name.
        let name = first.language == Language::English
            && self.inside
            && typed.starts_with(char::is_uppercase)
            && typed.chars().any(char::is_lowercase);
        let enough = if name { 110. } else { 62. };
        (best.score >= enough).then_some(word)
    }

    pub fn glided(&self, path: &[Point], learned: &Words) -> Vec<Found> {
        if !self.suggest {
            return Vec::new();
        }
        self.all(learned, |list| glide::search(list, &self.places, path, 6))
    }

    /// What sounds like the word that was heard, the likeliest first.
    fn alike(&self, heard: &str, learned: &Words, taught: &[String]) -> Vec<String> {
        let languages: Vec<_> = self.lists.iter().map(|l| l.language).collect();
        let look = |list: &List| {
            let found = sounds::alike(&list.words, list.language, heard);
            let found = found
                .into_iter()
                .map(|(score, word)| (score - list.less, word));
            found.collect::<Vec<_>>()
        };
        let look = &look;
        // At once, since the first time takes a while with each list.
        let mut found: Vec<_> = std::thread::scope(|scope| {
            let all = self.lists.iter().map(|l| scope.spawn(move || look(l)));
            let all: Vec<_> = all.collect();
            let all = all.into_iter().flat_map(|a| a.join().unwrap_or_default());
            all.collect()
        });
        if let Some(first) = languages.first() {
            // Someone's own words are likelier than the rest.
            let own = sounds::alike(learned, *first, heard);
            found.extend(own.into_iter().map(|(score, word)| (score + 20., word)));
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let taught = sounds::alike_added(taught, &languages, heard);
        let all = taught.into_iter().chain(found.into_iter().map(|f| f.1));
        let shouted = heard.chars().count() > 1 && !heard.chars().any(char::is_lowercase);
        all.filter(|w| !self.never.contains(&w.to_lowercase()))
            .map(|word| {
                // Elsewhere a capital means something, as in Essen and essen.
                if self.first || shouted {
                    written_like(&word, heard)
                } else {
                    word
                }
            })
            .filter(|w| w != heard)
            .collect()
    }

    /// What goes above the keys, and what space will do.
    pub fn guess(&self, learned: &Words, taught: &[String]) -> Guessed {
        let word = |text: String| Suggestion {
            text,
            kind: Kind::Word,
        };
        if !self.suggest {
            return (self.number, Vec::new(), None);
        }
        if !self.glided.is_empty() {
            let words = self.glided.iter().cloned().map(word).collect();
            return (self.number, words, None);
        }
        let typed = self.word.text();
        if let Some(heard) = &self.heard {
            let alike = self.alike(heard, learned, taught);
            if !alike.is_empty() {
                let mut words = vec![Suggestion {
                    text: heard.clone(),
                    kind: Kind::Typed,
                }];
                for text in alike {
                    if words.len() < 3 && !words.iter().any(|w| w.text == text) {
                        words.push(word(text));
                    }
                }
                return (self.number, words, None);
            }
            if typed.is_empty() {
                return (self.number, Vec::new(), None);
            }
        }
        if typed.is_empty() {
            let next = self.after.iter().take(3).map(|(next, _)| {
                word(if self.capital {
                    with_capital(next)
                } else {
                    next.clone()
                })
            });
            return (self.number, next.collect(), None);
        }
        let whole = self.search(learned, For::Whole, 3);
        let correction = self.shortcut.clone();
        let correction = correction.or_else(|| self.correct_with(learned, &whole));
        let mut all = self.search(learned, For::Beginning, 4);
        all.extend(whole);
        all.sort_by(|a, b| b.score.total_cmp(&a.score));

        let mut words = vec![Suggestion {
            text: typed.clone(),
            kind: Kind::Typed,
        }];
        if let Some(text) = &correction {
            let kind = if self.shortcut.is_some() {
                Kind::Shortcut
            } else {
                Kind::Correction
            };
            let text = text.clone();
            words.push(Suggestion { text, kind });
        }
        for found in all {
            let text = written_like(&found.word, &typed);
            if words.len() < 3 && !words.iter().any(|w| w.text == text) {
                words.push(word(text));
            }
        }
        (self.number, words, correction)
    }
}
