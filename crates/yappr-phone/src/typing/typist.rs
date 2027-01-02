//! What every press does. It knows the word that is being written and the text
//! before it, and nothing of Android.

use super::{
    Edit, KeyboardSettings, Kind, Now, Shift, Shortcut, Suggestion, Suggestions,
    field::{Capitals, Field},
    glide,
    guess::{self, For, Found, Typed, with_capital, written_like},
    layout::{Language, Places, Point, plain, upper},
    learned::Learned,
    pairs::{Context, Near, Pairs},
    sounds,
    tongue::{self, in_word, steps},
    words::{Id, Words},
};
use std::{
    collections::{HashSet, VecDeque},
    sync::{Arc, OnceLock},
};

/// Two taps on shift or space within this are a double tap.
const DOUBLE_TAP: u64 = 400;
/// A longer word is none.
const LONGEST: usize = 40;
/// A language that is less likely than this is ruled out, if there are two.
/// Nothing of it is suggested any more. With more of them, each is less likely
/// from the start.
const RULED_OUT: f32 = 0.06;
/// How likely a text is in the language on the keys, if there are two and nothing
/// else is known.
const ON_THE_KEYS: f32 = 0.6;
/// How likely it's in the language of the last text, and in that of the last one
/// in the same app.
const AS_BEFORE: f32 = 0.85;
const AS_IN_THIS_APP: f32 = 0.9;
/// No other language is less likely than this, in steps of how common words are.
const MOST_LESS: f32 = 90.;
/// The German list has English words such as "who", and the other way round. One
/// that is so much more common in a language that is ruled out belongs to that.
const BELONGS_THERE: f32 = 60.;
/// How much the word before counts for how likely one is.
const CONTEXT: f32 = 0.7;
/// So much likelier than an unknown word a correction has to be, and never less
/// likely than the least.
const CLEARLY: f32 = 60.;
const LEAST: f32 = 10.;
const ENOUGH: f32 = 95.;
/// The same for a word that exists but is rare.
const MORE_LIKELY: f32 = 31.;
/// It takes at most this many mistakes to be taken for another one.
const HARDLY_MISSED: f32 = 1.1;
/// How much likelier a noun has to be than the same word in small letters, as in
/// das Essen and wir essen.
const CAPITAL: f32 = 10.;
/// The same for how two German words are made one.
const COMPOUND: f32 = 60.;
/// How much rarer a word is with something such as l' before it than alone.
const SHORTENED: f32 = 30.;
/// So many letters each of them has at least, and it's this common, if one has a
/// slip in it.
const SHORTEST: usize = 4;
const WELL_KNOWN: u8 = 95;
/// How much better a word of the language that is ruled out has to fit before a
/// slip is left alone.
const FROM_THERE: f32 = 40.;
/// How much likelier than it is a word counts that was typed just so, when it's
/// looked at together with the next one.
const STAYS: f32 = 26.;
/// How much more sense both have to make before the first one is changed after all,
/// and how many others are tried for it.
const SECOND_LOOK: f32 = 24.8;
const TRIED: usize = 6;
/// What a word before gains if only its accents were left out, in a language where
/// many do that. The word after it says more than those before.
const LEFT_OUT: f32 = 40.;
/// What Spanish puts before a sentence.
const OPENING: [char; 2] = ['¿', '¡'];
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
    /// With what came after it, and the word before if that was changed, too.
    now: String,
    /// What was there instead of that one.
    earlier: Option<String>,
}

/// The word that was written last. The one after it can show that something else
/// was meant.
#[derive(Debug, Clone)]
struct Previous {
    typed: Typed,
    written: String,
    /// What it could have been. It's looked for once.
    others: Arc<OnceLock<Vec<(String, f32)>>>,
}

/// The word before, for a question.
#[derive(Clone)]
struct Before {
    asked: Asked,
    written: String,
    others: Arc<OnceLock<Vec<(String, f32)>>>,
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
pub struct Guess {
    number: u64,
    words: Vec<Suggestion>,
    correction: Option<String>,
    /// What the word before should be instead.
    earlier: Option<String>,
}

impl Guess {
    /// Whether this is the word before and this one, both changed.
    fn is(&self, text: &str) -> bool {
        let both = self.earlier.as_ref().zip(text.split_once(' '));
        both.is_some_and(|(earlier, (first, _))| earlier == first)
    }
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
    pairs: Vec<(Language, Arc<Pairs>)>,
    /// The app this is typed in, or nothing.
    app: String,
    /// The one that the next text is in.
    next_app: String,
    /// The language of what was typed in this app, if there is no doubt.
    here: Option<Language>,
    /// How likely each language was after the last text.
    last: Vec<(Language, f32)>,
    /// The same before this one.
    first: Vec<(Language, f32)>,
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
    previous: Option<Previous>,
    /// The field says what is in it. Only then a finished word may be changed.
    answers: bool,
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
            pairs: Vec::new(),
            app: String::new(),
            next_app: String::new(),
            here: None,
            last: Vec::new(),
            first: Vec::new(),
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
            previous: None,
            answers: false,
            deleted: false,
            kept: HashSet::new(),
            guess: None,
            number: 0,
        }
    }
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

/// The same with what is before it. What French puts together are two words, and
/// the first of them has no space after it.
fn split_last(language: Language, text: &str) -> Option<(&str, &str)> {
    let start = text.trim_end_matches(in_word).len();
    if language.is_elision(&text[start..]) {
        return Some((&text[..start], &text[start..]));
    }
    let word = last_word(text)?;
    let start = text.len() - 1 - word.len();
    let (short, rest) = language.shortened(word);
    Some((&text[..start + short.len()], rest))
}

/// Whether a sentence begins after this.
fn begins_sentence(before: &str) -> bool {
    let before = before.trim_end_matches(OPENING);
    let text = before.trim_end();
    let end = text.trim_end_matches(['"', '\'', ')', '“', '”', '’', '»', '«']);
    let line = before[text.len()..].contains('\n');
    line || end.is_empty() || end.ends_with(['.', '!', '?', '…'])
}

/// What the next word is looked up after.
fn context(language: Language, before: &str) -> Option<Context> {
    if let Some(sign) = context_sign(before) {
        return Some(Context {
            first: None,
            last: sign.to_owned(),
        });
    }
    let (earlier, last) = split_last(language, before)?;
    let first = context_sign(earlier).map(str::to_owned);
    let first = first.or_else(|| Some(split_last(language, earlier)?.1.to_lowercase()));
    Some(Context {
        first,
        last: last.to_lowercase(),
    })
}

fn context_sign(before: &str) -> Option<&'static str> {
    if before.ends_with('¿') {
        Some("¿")
    } else if before.ends_with('¡') {
        Some("¡")
    } else if begins_sentence(before) {
        Some(".")
    } else if before.ends_with(", ") {
        Some(",")
    } else {
        None
    }
}

/// Whether both are the same text. Only its end may be known.
fn alike(a: &str, b: &str) -> bool {
    let long = a.chars().count().min(b.chars().count()) >= 30;
    a == b || long && (a.ends_with(b) || b.ends_with(a))
}

impl Typist {
    pub fn goes_into(&mut self, app: &str) {
        app.clone_into(&mut self.next_app);
    }

    pub fn begin(
        &mut self,
        field: Field,
        settings: &KeyboardSettings,
        text: &str,
        learned: &mut Learned,
    ) {
        self.keep_language();
        if let Some(language) = self.here.take().filter(|_| self.learn) {
            learned.speaks(&self.app, language.code());
        }
        self.app.clone_from(&self.next_app);
        // It was in the app before, and says nothing about this one.
        self.before.clear();
        let language = settings.current();
        if language != self.language {
            self.language = language;
            self.places = Arc::new(Places::new(language));
        }
        self.languages = settings.read();
        self.words.retain(|(l, _)| self.languages.contains(l));
        self.pairs.retain(|(l, _)| self.languages.contains(l));
        self.first = self.expected(learned.spoken(&self.app));
        self.shortcuts.clone_from(&settings.shortcuts);
        self.field = field;
        self.correct = settings.correct && field.correct;
        self.learn = settings.learn && field.learn;
        self.kept.clear();
        self.shift = Shift::Off;
        self.shift_at = None;
        self.goes_on = false;
        let first = std::mem::take(&mut self.first);
        self.start_over(text);
        self.first = first;
    }

    pub fn set_words(&mut self, language: Language, words: Arc<Words>) {
        self.words.retain(|(l, _)| *l != language);
        self.pairs.retain(|(l, _)| *l != language);
        self.words.push((language, words));
        // Whoever waits for suggestions still gets them, now with these words.
        self.guess = None;
    }

    pub fn set_pairs(&mut self, language: Language, pairs: Arc<Pairs>) {
        self.pairs.retain(|(l, _)| *l != language);
        self.pairs.push((language, pairs));
        self.guess = None;
    }

    pub fn words(&self, language: Language) -> Option<Arc<Words>> {
        let words = self.words.iter().find(|(l, _)| *l == language);
        words.map(|(_, words)| words.clone())
    }

    /// What was found before no longer counts.
    pub fn look_again(&mut self) {
        self.guess = None;
        self.number += 1;
    }

    pub fn needs(&self) -> Option<super::List> {
        let words = |l: &&Language| !self.words.iter().any(|(w, _)| w == *l);
        let pairs = |l: &&Language| !self.pairs.iter().any(|(p, _)| p == *l);
        let all = || self.languages.iter();
        let missing = all().find(words).map(|&l| super::List::Words(l));
        let missing = missing.or_else(|| all().find(pairs).map(|&l| super::List::Pairs(l)));
        missing.filter(|_| self.field.suggest)
    }

    /// How likely each language is in a text that nobody has begun yet. `here` is
    /// the one that was last typed in this app.
    fn expected(&self, here: Option<&str>) -> Vec<(Language, f32)> {
        let count = self.languages.len() as f32;
        if count < 2. {
            return self.languages.iter().map(|&l| (l, 1.)).collect();
        }
        let split = |one: bool, much: f32| {
            if one {
                much
            } else {
                (1. - much) / (count - 1.)
            }
        };
        let last = |l: Language| {
            self.last
                .iter()
                .find(|(a, _)| *a == l)
                .map(|(_, much)| *much)
        };
        let all = self.languages.iter().enumerate().map(|(at, &language)| {
            let much = if let Some(here) = here {
                split(language.code() == here, AS_IN_THIS_APP)
            } else if let Some(last) = last(language) {
                last * AS_BEFORE + (1. - last) * (1. - AS_BEFORE) / (count - 1.)
            } else {
                split(at == 0, ON_THE_KEYS)
            };
            (language, much)
        });
        all.collect()
    }

    /// Which language this text is in, for the next one.
    fn keep_language(&mut self) {
        let words = self.before.split(|c| !in_word(c)).filter(|w| !w.is_empty());
        // Nothing is remembered from a private tab.
        let there = self.field.suggest && self.field.learn && self.words.len() > 1;
        if there && words.count() > 0 {
            // The full stop at the end says nothing about the language.
            let text = self.before.trim_end_matches(|c| !in_word(c));
            self.last = self.spoken_in(text);
            let sure = self.last.iter().find(|(_, much)| *much > 0.95);
            self.here = sure.map(|(language, _)| *language).or(self.here);
        }
    }

    /// How likely each language is after this text.
    fn spoken_in(&self, text: &str) -> Vec<(Language, f32)> {
        let known = |l: &Language| self.words.iter().find(|(w, _)| w == l);
        let there: Vec<_> = self.languages.iter().filter_map(known).collect();
        let first = |l: Language| {
            self.first
                .iter()
                .find(|(f, _)| *f == l)
                .map_or(0.5, |f| f.1)
        };
        let mut first: Vec<f32> = there.iter().map(|(l, _)| first(*l)).collect();
        let sum: f32 = first.iter().sum();
        first.iter_mut().for_each(|f| *f /= sum);
        let lists: Vec<_> = there.iter().map(|(l, words)| (*l, &**words)).collect();
        let after = if lists.len() < 2 {
            first
        } else {
            tongue::after(&lists, &first, text)
        };
        there.into_iter().map(|(l, _)| *l).zip(after).collect()
    }

    /// The lists, the one of the language that is likely being written first,
    /// with how much less likely each is than that. After the first few words of
    /// a sentence, the others are ruled out.
    fn lists(&self) -> Vec<List> {
        self.lists_after(&self.before)
    }

    fn lists_after(&self, before: &str) -> Vec<List> {
        let mut spoken = self.spoken_in(before);
        // The one on the keys stays first if there's no reason against it.
        spoken.sort_by(|a, b| b.1.total_cmp(&a.1));
        let most = spoken.first().map_or(1., |(_, much)| *much);
        let ruled_out = RULED_OUT * 2. / spoken.len().max(2) as f32;
        let lists = spoken.into_iter().filter_map(|(language, much)| {
            let words = self.words(language)?;
            let pairs = self.pairs.iter().find(|(l, _)| *l == language);
            let less = steps((much / most).max(1e-9).ln()) - steps(0.);
            Some(List {
                language,
                pairs: pairs.map(|(_, pairs)| pairs.clone()),
                context: context(language, before),
                words,
                less: (-less).min(MOST_LESS),
                ruled_out: much < ruled_out,
                strict: false,
            })
        });
        lists.collect()
    }

    /// The language that puts words together with an apostrophe, if this text may
    /// be in it.
    fn shortens(&self, before: &str) -> Option<Language> {
        let shortens = |l: &Language| !l.facts().elisions.is_empty();
        // Most have none, and don't have to look.
        self.languages.iter().find(|l| shortens(l))?;
        let lists = self.lists_after(before).into_iter();
        let mut open = lists.filter(|l| !l.ruled_out).map(|l| l.language);
        open.find(shortens)
    }

    /// The last word before the cursor.
    fn last_word(&self) -> Option<&str> {
        let short = |l: &&Language| !l.facts().elisions.is_empty();
        match self.languages.iter().find(short) {
            Some(&language) => Some(split_last(language, &self.before)?.1),
            None => last_word(&self.before),
        }
    }

    /// Whether this mark stands apart from the word before it here.
    fn is_apart(&self, mark: char) -> bool {
        let apart = |l: Language| l.facts().apart.contains(mark);
        if !self.languages.iter().any(|&l| apart(l)) {
            return false;
        }
        let language = self.lists().first().map_or(self.language, |l| l.language);
        // Another one after it doesn't.
        let word = |c: char| !".,!?;:".contains(c);
        apart(language) && self.before.trim_end().ends_with(word)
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
        if text.trim().is_empty() && !self.before.trim().is_empty() {
            // It was sent. What comes next is likely in the same language.
            self.keep_language();
            self.first = self.expected(None);
        }
        text.clone_into(&mut self.before);
        self.word = Typed::default();
        self.glided.clear();
        self.untouched = false;
        self.undo = None;
        self.previous = None;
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
        let before = self.before.trim_end_matches(OPENING);
        let text = before.trim_end();
        let open = text.len() < before.len() || text.is_empty() || self.spoken;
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
        self.answers = text.is_some();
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
                self.end_word(" ", learned)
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
                && (c.is_alphabetic()
                    || writing && (c == '\'' || c.is_ascii_digit())
                    || c == '\'' && self.may_be_letter(touch))
        });
        let Some(letter) = letter else {
            let stop = one.is_some_and(|c| ".,!?;:)".contains(c));
            if !self.word.letters.is_empty() {
                if stop {
                    return self.end_word(text, learned);
                }
                // Something like and/or or an address is written as it is.
                let word = self.word.text();
                return vec![self.commit(word + text)];
            }
            if stop && own_space && self.before.ends_with(' ') {
                if one.is_some_and(|mark| self.is_apart(mark)) {
                    self.own_space = true;
                    return vec![self.commit(format!("{text} "))];
                }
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
            edits.extend(self.end_word(" ", learned));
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
        let word = self.word.text();
        let short = |l: Language| l.is_elision(&word);
        if letter == '\'' && self.shortens(&self.before).is_some_and(short) {
            // What comes now is a word of its own.
            self.previous = None;
            edits.push(self.commit(word));
            return edits;
        }
        edits.push(self.compose());
        edits
    }

    /// Whether an apostrophe at the beginning of a word was likely meant to be the
    /// letter next to it. That can only be where it's between the letters.
    fn may_be_letter(&self, touch: Option<Point>) -> bool {
        let key = self.language.facts().rows.iter().any(|r| r.contains('\''));
        let begins = self.before.is_empty() || self.before.ends_with(char::is_whitespace);
        key && touch.is_some() && begins && self.word.letters.is_empty()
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
            let changed = !undo.now.trim_end().ends_with(&undo.typed);
            if self.learn && !shortcut && changed {
                learned.word(&undo.typed, true);
            }
            let mut edits = vec![self.delete(&undo.now)];
            if let Some(earlier) = undo.earlier {
                edits.push(self.commit(earlier + " "));
            }
            self.word = Typed::from(undo.typed.as_str());
            edits.push(self.compose());
            return edits;
        }
        if self.word.letters.is_empty() {
            self.previous = None;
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

    /// The word is over. This is where it's corrected, and the one before if it
    /// makes more sense now.
    fn end_word(&mut self, after: &str, learned: &mut Learned) -> Vec<Edit> {
        let typed = self.word.text();
        let shortcut = self.shortcut();
        let as_it_is = shortcut.is_some() || !self.glided.is_empty() || self.untouched;
        let (correction, earlier) = if as_it_is {
            (shortcut, None)
        } else if let Some(guess) = self.guess.take().filter(|g| g.number == self.number) {
            (guess.correction, guess.earlier)
        } else {
            // Typed faster than the suggestions came.
            let asked = self.asked(&[], learned.never_suggested());
            asked.corrections(learned.words())
        };
        let previous = self.previous.take().map(|p| p.written);
        let there = |p: &String| {
            self.before
                .strip_suffix(' ')
                .is_some_and(|b| b.ends_with(p))
        };
        let previous = previous.filter(there);
        let word = correction.unwrap_or_else(|| typed.clone());
        let now = word.clone() + after;
        let sure = as_it_is || self.kept.contains(&typed) || !self.correct;
        let next = (!sure && after == " ").then(|| Previous {
            typed: self.word.clone(),
            written: word.clone(),
            others: Arc::default(),
        });
        let mut edits = Vec::new();
        let changed = earlier.zip(previous);
        if let Some((earlier, previous)) = changed {
            edits.push(self.commit(now.clone()));
            edits.push(self.delete(&format!("{previous} {now}")));
            self.before.push_str(&earlier);
            self.before.push(' ');
            self.remember(&word, false, learned);
            self.before.push_str(&now);
            let now = format!("{earlier} {now}");
            edits.push(Edit::Commit { text: now.clone() });
            self.undo = Some(Undo {
                typed,
                now,
                earlier: Some(previous),
            });
        } else {
            self.remember(&word, false, learned);
            self.undo = (word != typed).then(|| Undo {
                typed,
                now: now.clone(),
                earlier: None,
            });
            edits.push(self.commit(now));
        }
        self.previous = next;
        edits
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
        if let Some(before) = self.last_word() {
            learned.pair(before, word);
        }
    }

    pub fn pick(&mut self, word: &str, text: Option<&str>, learned: &mut Learned) -> Vec<Edit> {
        self.look(text);
        self.undo = None;
        let two = |g: &Guess| g.number == self.number && g.is(word);
        if self.guess.as_ref().is_some_and(two) {
            // It's what space would do.
            let edits = self.end_word(" ", learned);
            self.previous = None;
            self.own_space = true;
            self.spoken = false;
            self.space_at = None;
            self.settle();
            return edits;
        }
        self.previous = None;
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
                .ends_with(|c: char| !c.is_whitespace() && !"([{\"'„“«¿¡".contains(c));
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
            edits.extend(self.end_word(" ", learned));
        } else if self
            .before
            .ends_with(|c: char| !c.is_whitespace() && !"([{\"'„“«¿¡/@#-_".contains(c))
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
        let short = self.shortens(&before[..start]);
        let short = short.filter(|_| word.contains('\'') && !self.was_heard(word));
        if short.is_some_and(|l| l.is_elision(word)) {
            return Vec::new();
        }
        let word = short.map_or(word, |l| l.shortened(word).1);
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
            .ends_with(|c: char| !c.is_whitespace() && !"([{\"'¿¡".contains(c))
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
        self.last_word().map(str::to_owned)
    }

    /// The word that was finished before the one that is being written.
    pub fn word_before(&self) -> Option<&str> {
        self.last_word().filter(|_| self.field.suggest)
    }

    /// Everything a search needs, so that nobody waits for it. `after` are words
    /// that often follow the one before, and how often.
    pub fn asked(&self, after: &[(String, u32)], never: &Arc<HashSet<String>>) -> Asked {
        let around = self.around.as_ref().map(Around::word);
        let written = Some(self.word.text()).filter(|w| self.untouched && self.was_heard(w));
        let first = self.around.as_ref().map_or("", |a| &a.left);
        let first = self.before.strip_suffix(first).unwrap_or(&self.before);
        let lists = self.lists();
        let correct = self.correct && !self.untouched && !self.kept.contains(&self.word.text());
        let previous = self
            .previous
            .as_ref()
            .filter(|_| correct && self.answers && self.glided.is_empty());
        let previous = previous.and_then(|p| {
            let before = self.before.strip_suffix(' ')?.strip_suffix(&*p.written)?;
            let asked = self.asked_for(before, p.typed.clone(), never);
            Some(Box::new(Before {
                asked,
                written: p.written.clone(),
                others: p.others.clone(),
            }))
        });
        let after = after
            .iter()
            .filter(|(word, _)| !never.contains(&word.to_lowercase()) && !is_foreign(&lists, word))
            .cloned()
            .collect();
        Asked {
            heard: around.or(written),
            first: begins_sentence(first),
            suggest: self.field.suggest,
            correct,
            previous,
            shortcut: self.shortcut(),
            lists,
            never: never.clone(),
            places: self.places.clone(),
            word: self.word.clone(),
            glided: self.glided.clone(),
            capital: self.shift != Shift::Off,
            inside: !self.before.trim_end().is_empty() && self.field.capitals != Capitals::Words,
            after,
            there: Arc::default(),
            number: self.number,
        }
    }

    /// The same for a word that was finished already.
    fn asked_for(&self, before: &str, word: Typed, never: &Arc<HashSet<String>>) -> Asked {
        Asked {
            heard: None,
            first: begins_sentence(before),
            suggest: true,
            correct: true,
            previous: None,
            shortcut: None,
            lists: self.lists_after(before),
            never: never.clone(),
            places: self.places.clone(),
            word,
            glided: Vec::new(),
            capital: false,
            inside: !before.trim_end().is_empty() && self.field.capitals != Capitals::Words,
            after: Vec::new(),
            there: Arc::default(),
            number: 0,
        }
    }

    /// Keeps what was found, for the next space, if it isn't too late.
    pub fn set_guess(&mut self, guess: Guess) -> Suggestions {
        let (number, words) = (guess.number, guess.words.clone());
        if number == self.number {
            self.guess = Some(guess);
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
    pairs: Option<Arc<Pairs>>,
    /// What was written before the word, as the pairs have it.
    context: Option<Context>,
    less: f32,
    /// The text is in another language. Nothing of this is suggested, but its
    /// words are still no mistakes.
    ruled_out: bool,
    /// Words that hardly ever stand here count as rarer than usual. That tells
    /// which word is meant before them, but not what they are themselves.
    strict: bool,
}

impl List {
    /// What often follows the word before.
    fn near(&self) -> Option<Near> {
        let (pairs, context) = self.pairs.as_ref().zip(self.context.as_ref())?;
        Some(pairs.near(context, &self.words))
    }

    /// How common a word is here, with regard to those before.
    fn common(&self, id: Id) -> f32 {
        let usual = f32::from(self.words.common(id));
        let near = self.near().and_then(|n| n.value(self.words.text(id)));
        near.map_or(usual, |here| self.in_context(usual, here))
    }

    fn in_context(&self, usual: f32, here: f32) -> f32 {
        let here = if self.strict { here } else { here.max(usual) };
        usual + CONTEXT * (here - usual)
    }
}

/// A question to the lists of words.
#[derive(Clone)]
pub struct Asked {
    /// The spoken word that someone went back to. It may have been heard wrong.
    heard: Option<String>,
    /// It's the first of a sentence.
    first: bool,
    suggest: bool,
    correct: bool,
    /// The word before, and what was written for it.
    previous: Option<Box<Before>>,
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
    /// How well a word of the languages that are ruled out would fit. It's looked
    /// for once.
    there: Arc<OnceLock<f32>>,
    number: u64,
}

/// Whether this is a word the way it's written here.
fn knows(words: &Words, word: &str) -> bool {
    how_common(words, word).is_some()
}

/// How common it is, if it's a word the way it's written here.
fn how_common(words: &Words, word: &str) -> Option<u8> {
    let shouted = word.chars().count() > 1 && !word.chars().any(char::is_lowercase);
    let mut spellings = words.spellings(word);
    let id = spellings.find(|&id| {
        let known = words.text(id);
        shouted || known == word || with_capital(known) == word
    })?;
    Some(words.common(id))
}

/// Whether a word belongs to a language that is ruled out. Someone's own words are
/// in no list, so they never do.
fn is_foreign(lists: &[List], word: &str) -> bool {
    // System is German, and system isn't.
    let exact = |l: &List| {
        let mut ids = l.words.spellings(word);
        ids.find(|&id| l.words.text(id) == word)
            .map(|id| l.words.common(id))
    };
    let (out, open): (Vec<&List>, Vec<&List>) = lists.iter().partition(|l| l.ruled_out);
    let there = out.iter().filter_map(|l| exact(l)).max();
    match open.iter().filter_map(|l| exact(l)).max() {
        Some(here) => {
            there.is_some_and(|there| f32::from(there) >= f32::from(here) + BELONGS_THERE)
        }
        None => {
            let known = |lists: &[&List]| lists.iter().any(|l| knows(&l.words, word));
            known(&out) && !known(&open)
        }
    }
}

impl Asked {
    /// How common two words in one would be, as German likes to make them. The
    /// rarer they are, the likelier it only looks like that.
    fn compound(&self, word: &str) -> Option<f32> {
        let compounds = |l: &&List| l.language.facts().compounds;
        let list = &self.lists.iter().find(compounds)?.words;
        let common = |part: &str| {
            let ids = list.spellings(part).map(|id| list.common(id));
            let common = ids.max().filter(|_| part.chars().count() > 2);
            common.map(|c| tongue::logarithm(c.into()))
        };
        let splits = word.char_indices().skip(3).filter_map(|(at, _)| {
            let (first, second) = word.split_at(at);
            let first = common(first).or_else(|| common(first.strip_suffix('s')?));
            Some(first? + common(second)?)
        });
        let best = splits.max_by(f32::total_cmp)?;
        Some(steps(best) + COMPOUND)
    }

    /// The same with a slip in one of the two words. The list can't have all that
    /// people put together.
    fn joined(&self, list: &Words) -> Vec<Found> {
        let letters = &self.word.letters;
        let mut found = Vec::new();
        for at in SHORTEST..(letters.len() + 1).saturating_sub(SHORTEST) {
            let part = |range: std::ops::Range<usize>| Typed {
                letters: letters[range.clone()].to_vec(),
                touches: self.word.touches[range].to_vec(),
            };
            let (first, second) = (part(0..at), part(at..letters.len()));
            let known = |part: &str| {
                let mut ids = list.spellings(part);
                ids.find(|&id| list.common(id) >= WELL_KNOWN && list.may_suggest(id))
            };
            let look = |part: &Typed| {
                let found = guess::search(list, &self.places, part, For::Whole, 1).pop();
                found.filter(|f| f.common >= WELL_KNOWN && f.word.chars().count() >= SHORTEST)
            };
            let text = first.text();
            let bare = known(&text).or_else(|| known(text.strip_suffix('s')?));
            let (start, end, sum, cost) = if let Some(id) = bare {
                let Some(end) = look(&second) else { continue };
                let sum = [list.common(id), end.common];
                (text, end.word, sum, end.cost)
            } else if let Some(id) = known(&second.text()) {
                let Some(start) = look(&first) else { continue };
                let sum = [list.common(id), start.common];
                (start.word, list.text(id).to_owned(), sum, start.cost)
            } else {
                continue;
            };
            let word = start.to_lowercase() + &end.to_lowercase();
            // It's a noun if the second one is.
            let noun = end.starts_with(char::is_uppercase);
            let likely = sum.map(|c| tongue::logarithm(c.into())).iter().sum();
            found.push(Found {
                word: if noun { with_capital(&word) } else { word },
                score: steps(likely) + COMPOUND - guess::MISTAKE * cost,
                cost,
                longer: false,
                common: 0,
            });
        }
        found.retain(|f| f.cost > 0.);
        found
    }

    /// Without the apostrophe, such as toffre. The list only has those that come
    /// up often.
    fn shortened(&self, list: &List) -> Vec<Found> {
        let letters = &self.word.letters;
        let small: String = letters.iter().flat_map(|c| c.to_lowercase()).collect();
        let elisions = list.language.facts().elisions.iter();
        let found = elisions.filter_map(|short| {
            let rest = small.strip_prefix(short.trim_end_matches('\''))?;
            let at = letters.len().checked_sub(rest.chars().count())?;
            // Only c'est, c'était and the like begin with c'.
            let begins = if *short == "c'" { "e" } else { "aeiouyh" };
            let fits = |c: Option<char>| c.is_some_and(|c| begins.contains(plain(c)));
            if !fits(letters.get(at).copied()) || letters.len() - at < SHORTEST {
                return None;
            }
            let part = Typed {
                letters: letters[at..].to_vec(),
                touches: self.word.touches[at..].to_vec(),
            };
            let ends = guess::search(&list.words, &self.places, &part, For::Whole, TRIED);
            let mut ends = ends.into_iter();
            let end = ends.find(|e| fits(e.word.chars().next()))?;
            let cost = end.cost + guess::NO_APOSTROPHE;
            Some(Found {
                word: format!("{short}{}", end.word),
                score: end.score - SHORTENED - guess::MISTAKE * guess::NO_APOSTROPHE,
                cost,
                longer: false,
                common: 0,
            })
        });
        found.collect()
    }

    /// The lists that something may be suggested from.
    fn open(&self) -> impl Iterator<Item = &List> {
        self.lists.iter().filter(|l| !l.ruled_out)
    }

    /// Looks through these lists at once, and leaves out what nobody wants.
    fn all(&self, learned: &Words, look: impl Fn(&Words) -> Vec<Found> + Sync) -> Vec<Found> {
        self.sorted(learned, &self.usual(&look), &look)
    }

    /// What is in the lists, whatever was written before. That takes longest.
    fn usual(&self, look: &(impl Fn(&Words) -> Vec<Found> + Sync)) -> Vec<Vec<Found>> {
        std::thread::scope(|scope| {
            let mut lists = self.open();
            let first = lists.next();
            // One after the other would take twice as long with two languages.
            let others: Vec<_> = lists.map(|l| scope.spawn(move || look(&l.words))).collect();
            let first = first.map(|l| look(&l.words));
            let others = others.into_iter().map(|o| o.join().unwrap_or_default());
            first.into_iter().chain(others).collect()
        })
    }

    /// The same for whole words, with those that are two in one.
    fn whole(&self, most: usize) -> Vec<Vec<Found>> {
        let look = |list: &Words| guess::search(list, &self.places, &self.word, For::Whole, most);
        let mut all = self.usual(&look);
        for (list, found) in self.open().zip(&mut all) {
            let poor = found.first().is_none_or(|f| f.score < ENOUGH);
            if poor && list.language.facts().compounds {
                found.extend(self.joined(&list.words));
            }
            if poor {
                found.extend(self.shortened(list));
            }
        }
        all
    }

    /// With what often follows the words before, the likeliest first.
    fn sorted(
        &self,
        learned: &Words,
        usual: &[Vec<Found>],
        look: &impl Fn(&Words) -> Vec<Found>,
    ) -> Vec<Found> {
        let mut found: Vec<Found> = Vec::new();
        for (list, usual) in self.open().zip(usual) {
            let start = found.len();
            found.extend(usual.iter().cloned());
            if let Some(near) = list.near() {
                for one in found[start..].iter_mut().filter(|_| list.strict) {
                    let common = f32::from(one.common);
                    let here = near.value(&one.word).unwrap_or(common);
                    one.score += (list.in_context(common, here) - common).min(0.);
                }
                for mut one in look(&near.words) {
                    let mut ids = list.words.spellings(&one.word);
                    let id = ids.find(|&id| list.words.text(id) == one.word);
                    let usual = id.map_or(0., |id| f32::from(list.words.common(id)));
                    let here = near.value(&one.word).unwrap_or(usual);
                    one.score += list.in_context(usual, here) - f32::from(one.common);
                    found.push(one);
                }
            }
            found[start..].iter_mut().for_each(|f| f.score -= list.less);
        }
        if self.lists.iter().any(|l| l.ruled_out) {
            // What someone added themselves is welcome in every language.
            found.retain(|f| knows(learned, &f.word) || !is_foreign(&self.lists, &f.word));
        }
        found.extend(look(learned));
        found.retain(|f| !self.never.contains(&f.word.to_lowercase()));
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut seen = HashSet::new();
        found.retain(|f| seen.insert(f.word.clone()));
        found
    }

    fn search(&self, learned: &Words, what: For, most: usize) -> Vec<Found> {
        // Some of them may be unwanted.
        let ruled_out = self.lists.iter().any(|l| l.ruled_out);
        let most = most + if self.never.is_empty() { 0 } else { 3 };
        let most = most + if ruled_out { 3 } else { 0 };
        let look = |list: &Words| guess::search(list, &self.places, &self.word, what, most);
        let usual = match what {
            For::Whole => self.whole(most),
            For::Beginning => self.usual(&look),
        };
        let mut found = self.sorted(learned, &usual, &look);
        if self.leaves_out_accents() {
            // Nobody holds a key for an accent that isn't meant.
            let typed = self.word.text();
            found.retain(|f| !self.lacks_accents(&f.word, &typed));
        }
        self.as_usual(&mut found);
        found
    }

    /// What someone wrote after the same word before is likelier.
    fn as_usual(&self, found: &mut [Found]) {
        for found in found.iter_mut() {
            let times = self.after.iter().find(|(w, _)| *w == found.word);
            found.score += times.map_or(0., |(_, t)| 12. + 6. * (*t).min(4) as f32);
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
    }

    /// What space will make of the word, if anything, and of the one before.
    pub fn corrections(&self, learned: &Words) -> (Option<String>, Option<String>) {
        self.look_back(learned).unwrap_or_else(|| {
            let found = self.search(learned, For::Whole, 3);
            (self.correct_with(learned, &found), None)
        })
    }

    /// What this word may be, each with how likely that is.
    fn others(&self, learned: &Words) -> Vec<(String, f32)> {
        let typed = self.word.text();
        let same = self.correct_with(learned, &[]);
        let same = same.unwrap_or_else(|| typed.clone());
        let mut all = vec![(same, self.as_typed(learned))];
        for one in self.search(learned, For::Whole, TRIED) {
            let word = written_like(&one.word, &typed);
            if all.len() <= TRIED && !all.iter().any(|(w, _)| *w == word) {
                all.push((word, one.score));
            }
        }
        all
    }

    /// Looks at the word before once more, now that the next one is there. Both
    /// have to make sense together. None if there is nothing to look at.
    fn look_back(&self, learned: &Words) -> Option<(Option<String>, Option<String>)> {
        let before = self.previous.as_ref()?;
        if self.shortcut.is_some() || knows(learned, &before.asked.word.text()) {
            return None;
        }
        let others = before.others.get_or_init(|| before.asked.others(learned));
        if others.len() < 2 || !others.iter().any(|(w, _)| *w == before.written) {
            return None;
        }
        let look = |list: &Words| guess::search(list, &self.places, &self.word, For::Whole, TRIED);
        let usual = self.whole(TRIED);
        let typed_now = self.word.text();
        // How likely each is together with the best that can follow it.
        let together = |word: &str, score: f32, strict: bool| {
            let mut asked = self.after(word);
            asked.lists.iter_mut().for_each(|l| l.strict = strict);
            if word != before.written {
                asked.after.clear();
            }
            let mut found = asked.sorted(learned, &usual, &look);
            if self.leaves_out_accents() {
                found.retain(|f| !self.lacks_accents(&f.word, &typed_now));
            }
            asked.as_usual(&mut found);
            let correction = asked.correct_with(learned, &found);
            let next = asked.as_typed(learned);
            let next = match (&correction, found.first()) {
                (Some(_), Some(first)) => first.score.max(next),
                _ => next,
            };
            let near = asked.lists.first().and_then(List::near);
            let rest = near.map_or(0., |n| n.rest);
            (score + next - CONTEXT * rest, correction)
        };
        let typed = before.asked.word.text();
        let all = others.iter().map(|(word, score)| {
            let left_out =
                before.asked.leaves_out_accents() && before.asked.lacks_accents(&typed, word);
            let easier = if left_out { LEFT_OUT } else { 0. };
            let (both, correction) = together(word, score + easier, true);
            (both, word, correction)
        });
        let mut all: Vec<_> = all.collect();
        let now = all
            .iter()
            .position(|(_, word, _)| **word == before.written)?;
        let now = all.swap_remove(now);
        let best = all.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
        let changed = best.0 > now.0 + SECOND_LOOK;
        let (_, word, correction) = if changed { best } else { now };
        let correction = if self.leaves_out_accents() {
            together(word, 0., false).1
        } else {
            correction
        };
        Some((correction, changed.then(|| word.clone())))
    }

    /// The same question if this was the word before.
    fn after(&self, word: &str) -> Asked {
        let mut asked = self.clone();
        asked.previous = None;
        for list in &mut asked.lists {
            if let Some(context) = &mut list.context {
                let (short, rest) = list.language.shortened(word);
                context.last = rest.to_lowercase();
                if !short.is_empty() {
                    context.first = Some(short.to_lowercase());
                }
            }
        }
        asked
    }

    /// How likely another word has to be to replace what was typed.
    fn as_typed(&self, learned: &Words) -> f32 {
        let typed = self.word.text();
        if knows(learned, &typed) {
            return f32::from(u8::MAX);
        }
        let same = self.lists.iter().flat_map(|l| {
            let ids = l.words.spellings(&typed);
            ids.map(move |id| l.common(id) - l.less)
        });
        let same = same.max_by(f32::total_cmp);
        same.map_or_else(|| self.enough(&typed), |common| common + STAYS)
    }

    /// The same for one that is in no list. The more it looks like a word, the
    /// likelier it is one.
    fn enough(&self, typed: &str) -> f32 {
        let Some(first) = self.lists.first() else {
            return f32::MAX;
        };
        // In the middle of a sentence this is a name, or a noun in German.
        let capital = self.inside
            && !self.first
            && typed.starts_with(char::is_uppercase)
            && typed.chars().any(char::is_lowercase);
        let meant = if capital {
            first.language.facts().name_stays
        } else {
            0.
        };
        let unknown = steps(tongue::unknown(&first.words, typed));
        let enough = (unknown + CLEARLY).clamp(LEAST, ENOUGH) + meant;
        enough.max(self.compound(typed).unwrap_or(LEAST))
    }

    fn correct_with(&self, learned: &Words, found: &[Found]) -> Option<String> {
        let typed = self.word.text();
        let odd = |c: char| c.is_ascii_digit() || c == '-';
        // iPhone and the like are meant.
        let inner =
            typed.chars().skip(1).any(char::is_uppercase) && typed.chars().any(char::is_lowercase);
        if !self.correct || typed.contains(odd) || typed.ends_with('\'') || inner {
            return None;
        }
        if knows(learned, &typed) {
            return None;
        }
        let best = found.first();
        let best = best.map(|b| (b, written_like(&b.word, &typed)));
        if best.as_ref().is_some_and(|(_, word)| *word == typed) {
            return None;
        }
        // The same letters, though maybe not the same capitals.
        let same = self.lists.iter().flat_map(|l| {
            let ids = l.words.spellings(&typed);
            ids.map(move |id| (l, id, l.common(id) - l.less))
        });
        // Another language only says that it's a word, not how to write it.
        let same = same.max_by(|a, b| {
            let open = b.0.ruled_out.cmp(&a.0.ruled_out);
            open.then(a.2.total_cmp(&b.2))
        });
        if let Some((list, id, common)) = same {
            // Cant is a word, but hardly anyone means it. Neither fur in the
            // middle of German.
            if let Some((best, word)) = best {
                let other = word.to_lowercase() != typed.to_lowercase();
                let likelier = best.score >= common + self.more_likely(&typed, &word);
                if other && likelier && best.cost < HARDLY_MISSED {
                    return Some(word);
                }
            }
            if list.ruled_out {
                return None;
            }
            // A meeting is written like that in English, but not in German.
            let same = written_like(list.words.text(id), &typed);
            let mut spellings = list.words.spellings(&typed);
            let as_typed = spellings.find(|&id| list.words.text(id) == typed);
            let likelier = match as_typed {
                Some(id) => common + list.less >= list.common(id) + CAPITAL,
                None => !knows(&list.words, &typed),
            };
            return Some(same).filter(|same| *same != typed && likelier);
        }
        let (best, word) = best?;
        if best.cost < 0.01 {
            return Some(word);
        }
        if self.is_borrowed(best.score) {
            return None;
        }
        if self.leaves_out_accents() && self.lacks_accents(&typed, &word) {
            // Hardly anyone means something else with deja.
            return (best.score >= LEAST).then_some(word);
        }
        (best.score >= self.enough(&typed)).then_some(word)
    }

    /// How much likelier another word has to be than one that exists as well.
    fn more_likely(&self, typed: &str, other: &str) -> f32 {
        if self.lacks_accents(typed, other) {
            let first = self.lists.first();
            first.map_or(MORE_LIKELY, |l| l.language.facts().accent_likelier)
        } else {
            MORE_LIKELY
        }
    }

    /// Whether this is in a language in which many leave them out.
    fn leaves_out_accents(&self) -> bool {
        let first = self.lists.first();
        first.is_some_and(|l| l.language.facts().accent_likelier < MORE_LIKELY)
    }

    /// Whether only the accents of the other word were left out.
    fn lacks_accents(&self, typed: &str, other: &str) -> bool {
        let small = |word: &str| word.to_lowercase();
        let (typed, other) = (small(typed), small(other));
        // Ouf is no œuf without its accent.
        typed != other && !other.contains('œ') && other.chars().map(plain).eq(typed.chars())
    }

    /// Whether it's rather a slip in a word of the language that is ruled out,
    /// with this score to beat.
    fn is_borrowed(&self, score: f32) -> bool {
        let there = self.there.get_or_init(|| {
            let others = self.lists.iter().filter(|l| l.ruled_out);
            let best = others.filter_map(|list| {
                let found = guess::search(&list.words, &self.places, &self.word, For::Whole, 1);
                Some(found.first()?.score)
            });
            best.fold(f32::MIN, f32::max)
        });
        there - FROM_THERE > score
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
            let all = self.open().map(|l| scope.spawn(move || look(l)));
            let all: Vec<_> = all.collect();
            let all = all.into_iter().flat_map(|a| a.join().unwrap_or_default());
            all.collect()
        });
        found.retain(|(_, word)| !is_foreign(&self.lists, word));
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

    /// What likely comes next, first what someone wrote themselves. At the
    /// beginning of a text there is nothing to go by.
    fn next_words(&self) -> Vec<String> {
        let own = self.after.iter().map(|(word, _)| word.clone());
        let mut usual: Vec<(f32, String)> = Vec::new();
        for list in self.open() {
            if list.context.as_ref().is_none_or(|c| c.last == ".") {
                continue;
            }
            let after = list.near().map_or(Vec::new(), |n| n.likeliest(12));
            usual.extend(after.into_iter().map(|(word, v)| (v - list.less, word)));
        }
        usual.sort_by(|a, b| b.0.total_cmp(&a.0));
        let usual = usual.into_iter().map(|(_, word)| word);
        let usual = usual
            .filter(|w| !self.never.contains(&w.to_lowercase()) && !is_foreign(&self.lists, w));
        own.chain(usual).collect()
    }

    /// What goes above the keys, and what space will do.
    pub fn guess(&self, learned: &Words, taught: &[String]) -> Guess {
        let word = |text: String| Suggestion {
            text,
            kind: Kind::Word,
        };
        let only = |words: Vec<Suggestion>| Guess {
            number: self.number,
            words,
            ..Guess::default()
        };
        if !self.suggest {
            return only(Vec::new());
        }
        if !self.glided.is_empty() {
            let words = self.glided.iter().cloned().map(word).collect();
            return only(words);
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
                return only(words);
            }
            if typed.is_empty() {
                return only(Vec::new());
            }
        }
        if typed.is_empty() {
            let mut words: Vec<Suggestion> = Vec::new();
            for next in self.next_words() {
                let next = if self.capital {
                    with_capital(&next)
                } else {
                    next
                };
                if words.len() < 3 && !words.iter().any(|w| w.text == next) {
                    words.push(word(next));
                }
            }
            return only(words);
        }
        let whole = self.search(learned, For::Whole, 3);
        let (correction, earlier) = match &self.shortcut {
            Some(shortcut) => (Some(shortcut.clone()), None),
            None => self
                .look_back(learned)
                .unwrap_or_else(|| (self.correct_with(learned, &whole), None)),
        };
        let mut all = self.search(learned, For::Beginning, 4);
        all.extend(whole);
        all.sort_by(|a, b| b.score.total_cmp(&a.score));

        let mut words = vec![Suggestion {
            text: typed.clone(),
            kind: Kind::Typed,
        }];
        // Both words are shown if the one before changes, too.
        let both = earlier.as_ref();
        let both = both.map(|e| format!("{e} {}", correction.as_ref().unwrap_or(&typed)));
        if let Some(text) = both.as_ref().or(correction.as_ref()) {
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
        Guess {
            number: self.number,
            words,
            correction,
            earlier,
        }
    }
}
