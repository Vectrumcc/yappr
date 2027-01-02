//! What someone means who typed this: the word itself, one that starts like it,
//! or one that slightly missed fingers would make.

use super::{
    layout::{Places, Point, distance, plain, upper},
    words::{At, Id, Words},
};
use std::{cmp::Ordering, collections::BinaryHeap};

/// A word as it was typed, with where the finger was for each letter, if known.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Typed {
    pub letters: Vec<char>,
    pub touches: Vec<Option<Point>>,
}

impl Typed {
    pub fn text(&self) -> String {
        self.letters.iter().collect()
    }

    pub fn push(&mut self, letter: char, touch: Option<Point>) {
        self.letters.push(letter);
        self.touches.push(touch);
    }

    pub fn pop(&mut self) {
        self.letters.pop();
        self.touches.pop();
    }
}

impl From<&str> for Typed {
    fn from(text: &str) -> Self {
        let letters: Vec<char> = text.chars().collect();
        Self {
            touches: vec![None; letters.len()],
            letters,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub word: String,
    pub score: f32,
    /// How many mistakes it takes, about. 0 for what was typed.
    pub cost: f32,
    /// It goes on after what was typed.
    pub longer: bool,
    pub common: u8,
}

/// What one mistake costs, in steps of how common a word is.
pub const MISTAKE: f32 = 46.;
/// What it costs that a finger was closer to another letter, and how much for the
/// square of the distance.
const NOT_HIT: f32 = 0.1;
const FURTHER: f32 = 0.9;
/// What it costs that a word goes on, and each letter that is still to come.
const LONGER: f32 = 2.;
const EACH_LETTER: f32 = 1.;
/// What it costs that a letter has no dots, if there is no key with them and if
/// there is one.
const NO_KEY: f32 = 0.18;
const OWN_KEY: f32 = 0.7;
/// Two letters the other way round, one that was left out, and one too many.
const SWAPPED: f32 = 0.8;
const LEFT_OUT: f32 = 0.7;
const TWICE: f32 = 0.7;
const TOO_MANY: f32 = 1.7;
pub const NO_APOSTROPHE: f32 = 0.25;
/// A mistake in the first letter is rare.
const FIRST: f32 = 0.08;
/// The search gives up after this many steps, so that it always ends in time.
const MOST_STEPS: usize = 6_000;

struct State {
    bound: f32,
    at: At,
    /// How many letters are used up.
    used: usize,
    cost: f32,
    /// How many letters came after what was typed.
    extra: u8,
    /// The letter that led here.
    last: char,
    /// This isn't a place to go on from but a finished word.
    word: Option<Id>,
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for State {}
impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for State {
    fn cmp(&self, other: &Self) -> Ordering {
        let words = self.word.is_some().cmp(&other.word.is_some());
        self.bound.total_cmp(&other.bound).then(words)
    }
}

fn most_mistakes(letters: usize) -> f32 {
    match letters {
        0 | 1 => 0.8,
        2 => 1.05,
        3 | 4 => 1.7,
        5..=7 => 2.6,
        _ => 3.6,
    }
}

fn longer(extra: u8) -> f32 {
    if extra == 0 {
        0.
    } else {
        LONGER + EACH_LETTER * f32::from(extra)
    }
}

/// How bad it is to have hit one letter instead of the other.
fn miss(typed: char, touch: Option<Point>, wanted: char, places: &Places) -> f32 {
    if typed == wanted {
        return 0.;
    }
    if plain(typed) == plain(wanted) {
        let own = places.iter().any(|(c, _)| c == wanted);
        return if own { OWN_KEY } else { NO_KEY };
    }
    match (touch, places.of(typed), places.of(wanted)) {
        // How much further away it was from this letter than from the other one.
        (Some(touch), Some(typed), Some(wanted)) => {
            let further = distance(touch, wanted).powi(2) - distance(touch, typed).powi(2);
            (NOT_HIT + FURTHER * further).clamp(0.1, 2.)
        }
        (_, Some(typed), Some(wanted)) => (0.3 + 0.7 * distance(typed, wanted)).min(2.),
        _ => 2.,
    }
}

fn left_out(wanted: char, last: char) -> f32 {
    match wanted {
        '\'' => NO_APOSTROPHE,
        '-' => 0.5,
        _ if wanted == last => 0.6,
        _ => LEFT_OUT,
    }
}

/// What to look for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For {
    /// Words that are over with what was typed.
    Whole,
    /// Those that go on, too.
    Beginning,
}

/// The likeliest words, the best first. `most` is how many.
pub fn search(words: &Words, places: &Places, typed: &Typed, what: For, most: usize) -> Vec<Found> {
    let letters: Vec<char> = typed
        .letters
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let limit = most_mistakes(letters.len());
    let mut found: Vec<Found> = Vec::new();
    let mut heap = BinaryHeap::new();
    heap.push(State {
        bound: f32::MAX,
        at: Words::ROOT,
        used: 0,
        cost: 0.,
        extra: 0,
        last: ' ',
        word: None,
    });
    let mut steps = 0;
    while let Some(state) = heap.pop() {
        if let Some(id) = state.word {
            let word = words.text(id);
            if !found.iter().any(|f| f.word == word) {
                found.push(Found {
                    word: word.to_owned(),
                    score: state.bound,
                    cost: state.cost,
                    longer: state.extra > 0,
                    common: words.common(id),
                });
                if found.len() == most {
                    break;
                }
            }
            continue;
        }
        steps += 1;
        if steps > MOST_STEPS {
            break;
        }
        let mut go = |to: super::words::Step, used: usize, cost: f32, extra: u8| {
            if cost > limit {
                return;
            }
            let score = |common: u8| f32::from(common) - MISTAKE * cost - longer(extra);
            let next = |bound, word| State {
                bound,
                at: to.at,
                used,
                cost,
                extra,
                last: to.letter,
                word,
            };
            heap.push(next(score(to.best), None));
            if used == letters.len() {
                for id in to.word.into_iter().flat_map(|id| words.alike(id)) {
                    if words.may_suggest(id) {
                        heap.push(next(score(words.common(id)), Some(id)));
                    }
                }
            }
        };
        let State { at, used, cost, .. } = state;
        let first = if used == 0 { FIRST } else { 0. };
        let Some(&typed_here) = letters.get(used) else {
            for step in words.after(at) {
                match what {
                    For::Beginning => go(step, used, cost, state.extra.saturating_add(1)),
                    // The last letters may be left out as well.
                    For::Whole => go(step, used, cost + left_out(step.letter, state.last), 0),
                }
            }
            continue;
        };
        let touch = typed.touches[used];
        for step in words.after(at) {
            let wanted = step.letter;
            let missed = miss(typed_here, touch, wanted, places);
            go(
                step,
                used + 1,
                cost + missed
                    + if plain(wanted) != plain(typed_here) {
                        first
                    } else {
                        0.
                    },
                0,
            );
            // Left out.
            go(step, used, cost + first + left_out(wanted, state.last), 0);
            if let Some(&then) = letters.get(used + 1) {
                // The other way round.
                if then == wanted && then != typed_here {
                    for after in words.after(step.at).filter(|s| s.letter == typed_here) {
                        go(after, used + 2, cost + SWAPPED + first, 0);
                    }
                }
                let written = matches!(
                    (wanted, typed_here, then),
                    ('ä', 'a', 'e')
                        | ('ö', 'o', 'e')
                        | ('ü', 'u', 'e')
                        | ('ß', 's', 's')
                        | ('œ', 'o', 'e')
                );
                if written {
                    go(step, used + 2, cost + 0.3, 0);
                }
            }
        }
        // One too many. The place in the list stays the same.
        if used > 0 {
            let cost = cost
                + if typed_here == state.last {
                    TWICE
                } else {
                    TOO_MANY
                };
            // Without a letter behind it there would be no word to end with.
            if cost <= limit {
                let bound = state.bound - (cost - state.cost) * MISTAKE;
                heap.push(State {
                    bound,
                    used: used + 1,
                    cost,
                    word: None,
                    ..state
                });
                if used + 1 == letters.len() {
                    end_here(words, &mut heap, &state, cost);
                }
            }
        }
    }
    found
}

/// The word that ended before a letter too many.
fn end_here(words: &Words, heap: &mut BinaryHeap<State>, state: &State, cost: f32) {
    if let Some(id) = words.word_at(state.at).filter(|&id| words.may_suggest(id)) {
        heap.push(State {
            bound: f32::from(words.common(id)) - MISTAKE * cost,
            cost,
            extra: 0,
            word: Some(id),
            ..*state
        });
    }
}

/// Writes a word the way the typed one begins: in capitals or with one.
pub fn written_like(word: &str, typed: &str) -> String {
    let is_upper = |c: char| c.is_uppercase();
    let letters = typed.chars().filter(|c| c.is_alphabetic()).count();
    if letters > 1 && !typed.chars().any(char::is_lowercase) {
        return word.chars().map(|c| upper(&c.to_string())).collect();
    }
    if typed.starts_with(is_upper) {
        return with_capital(word);
    }
    word.to_owned()
}

pub fn with_capital(word: &str) -> String {
    let mut letters = word.chars();
    match letters.next() {
        Some(first) => upper(&first.to_string()) + letters.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typing::layout::Language;

    fn list(language: Language) -> Words {
        let file = format!(
            "{}/words/{}.txt",
            env!("CARGO_MANIFEST_DIR"),
            language.code()
        );
        Words::read(&std::fs::read_to_string(file).unwrap())
    }

    #[track_caller]
    fn check(language: Language, pairs: &[(&str, &str)]) {
        let words = list(language);
        let places = Places::new(language);
        let mut wrong = Vec::new();
        for (typed, wanted) in pairs {
            let found = search(&words, &places, &Typed::from(*typed), For::Whole, 3);
            if found.first().is_none_or(|f| f.word != *wanted) {
                wrong.push(format!("{typed}: {found:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn english_slips_are_understood() {
        check(
            Language::English,
            &[
                ("teh", "the"),
                ("dont", "don't"),
                ("helllo", "hello"),
                ("becuase", "because"),
                ("tomorow", "tomorrow"),
                ("definately", "definitely"),
                ("wprld", "world"),
                ("keybiard", "keyboard"),
                ("recieve", "receive"),
                ("i", "I"),
                ("thst", "that"),
                ("wouls", "would"),
                ("goood", "good"),
            ],
        );
    }

    #[test]
    fn german_slips_are_understood() {
        check(
            Language::German,
            &[
                ("nciht", "nicht"),
                ("haus", "Haus"),
                ("fuer", "für"),
                ("fur", "für"),
                ("strase", "Straße"),
                ("koennen", "können"),
                ("naturlich", "natürlich"),
                ("vieleicht", "vielleicht"),
                ("morgrn", "morgen"),
                ("groß", "groß"),
            ],
        );
    }

    #[test]
    fn a_beginning_is_enough() {
        let words = list(Language::English);
        let places = Places::new(Language::English);
        let found = search(&words, &places, &"tomorr".into(), For::Beginning, 3);
        assert_eq!(found[0].word, "tomorrow");
        assert!(found[0].longer);
    }

    #[test]
    fn where_the_finger_was_matters() {
        let words = Words::read("cat\t100\ncar\t100\n");
        let places = Places::new(Language::English);
        for (x, wanted) in [(3.8, "car"), (4.3, "cat")] {
            // Both times it was the row above, between r and t.
            let mut typed = Typed::from("ca");
            typed.push('g', Some((x, 1.02)));
            assert_eq!(
                search(&words, &places, &typed, For::Whole, 1)[0].word,
                wanted
            );
        }
    }

    #[test]
    fn words_are_written_like_what_was_typed() {
        assert_eq!(written_like("straße", "STR"), "STRAẞE");
        assert_eq!(written_like("übung", "Ub"), "Übung");
        assert_eq!(written_like("Haus", "ha"), "Haus");
        assert_eq!(written_like("the", "T"), "The");
    }

    #[test]
    #[ignore = "measures"]
    fn how_long_it_takes() {
        for language in Language::ALL {
            let start = std::time::Instant::now();
            let words = list(language);
            println!("{language:?} read in {:?}", start.elapsed());
            let places = Places::new(language);
            for text in [
                "t",
                "a",
                "sch",
                "helo",
                "becuase",
                "unverstaendlihc",
                "qqqqqqq",
                "internationalisatoin",
            ] {
                let start = std::time::Instant::now();
                let found = search(&words, &places, &text.into(), For::Beginning, 6);
                let all: Vec<_> = found.iter().map(|f| &f.word).collect();
                println!("{text}: {:?} {all:?}", start.elapsed());
            }
        }
    }
}
