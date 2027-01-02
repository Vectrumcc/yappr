//! Which words sound alike, for those that were heard wrong. A word becomes its
//! sounds, roughly. Those with the same consonants are looked at, and the vowels
//! say how close they are.

use super::{
    languages::{Language, Rule},
    words::Words,
};
use std::{collections::HashSet, sync::LazyLock};

/// `y` for ei, `W` for eu, `Q` for au. The other capitals are what French says
/// through the nose, as in sans, vin and bon.
const VOWELS: &str = "aeiouöüyWQAIO";
/// Further away, nobody mixes them up.
const FARTHEST: f32 = 0.7;

fn is_vowel(sound: char) -> bool {
    VOWELS.contains(sound)
}

/// Sounds that are easily mixed up are the same consonant. 0 isn't counted.
fn consonant(sound: char) -> u64 {
    match sound {
        'p' | 'b' => 1,
        'f' | 'v' => 2,
        'w' => 3,
        't' | 'd' => 4,
        'k' | 'g' => 5,
        's' | 'z' | 'Z' => 6,
        'S' | 'C' | 'J' | 'x' => 7,
        'l' => 8,
        'm' | 'n' => 9,
        'r' => 10,
        'T' => 11,
        'j' => 12,
        _ => 0,
    }
}

/// All its consonants in one number.
fn key(sounds: &[char]) -> u64 {
    let all = sounds.iter().map(|&s| consonant(s)).filter(|&c| c != 0);
    all.take(16).fold(0, |key, c| key << 4 | c)
}

/// How many letters `at` a place these are, if they are there. A `<` at the end
/// says that e, i or y comes next, and a `_` that n, m and vowels don't.
fn begins(letters: &[char], at: usize, with: &str) -> Option<usize> {
    let mut rest = letters[at..].iter();
    let mut count = 0;
    for wanted in with.chars() {
        let there = rest.next();
        let fits = match wanted {
            '<' => there.is_some_and(|c| "eiyéèêëíî".contains(*c)),
            '_' => there.is_none_or(|c| !"aeiouyéèêëàâîïôûùœhnm".contains(*c)),
            _ => {
                count += 1;
                there == Some(&wanted)
            }
        };
        if !fits {
            return None;
        }
    }
    Some(count)
}

/// A rule for each letter of the alphabet and one for all others. Looking through
/// all of them at every letter would take most of the time.
type ByLetter = [Vec<Rule>; 27];

fn number(letter: char) -> usize {
    match letter {
        'a'..='z' => letter as usize - 'a' as usize,
        _ => 26,
    }
}

static BY_LETTER: LazyLock<Vec<ByLetter>> = LazyLock::new(|| {
    let of = |language: &Language| {
        std::array::from_fn(|at| {
            let begin = |r: &&Rule| r.0.chars().next().map(number) == Some(at);
            let rules = language.facts().sounds.anywhere.iter();
            rules.filter(begin).copied().collect()
        })
    };
    Language::ALL.iter().map(of).collect()
});

/// What a word sounds like.
fn sounds(language: Language, word: &str) -> Vec<char> {
    let letters: Vec<char> = word
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphabetic())
        .collect();
    let facts = &language.facts().sounds;
    let by_letter = &BY_LETTER[language as usize];
    let whole = |(from, _): &&Rule| begins(&letters, 0, from) == Some(letters.len());
    if let Some((_, to)) = facts.whole.iter().find(whole) {
        return to.chars().collect();
    }
    let vowel = |at: usize| {
        letters
            .get(at)
            .is_some_and(|c| "aeiouyäöüéèàáíóú".contains(*c))
    };
    let mut all: Vec<char> = Vec::with_capacity(letters.len());
    let mut at = 0;
    while at < letters.len() {
        let fits = |rule: &Rule| Some((begins(&letters, at, rule.0)?, *rule));
        let start = facts.starts.iter().filter(|_| at == 0).find_map(fits);
        // China isn't Chaos.
        let start = start.filter(|(_, (from, _))| {
            *from != "ch" || !matches!(letters.get(2), Some('e' | 'i' | 'y'))
        });
        let letter = letters[at];
        let end = || {
            let mut ends = facts.ends.iter().filter_map(fits);
            // Without another vowel, the e isn't silent.
            let silent = |from: &str| !from.starts_with('e') || all.iter().any(|&s| is_vowel(s));
            ends.find(|(count, (from, _))| at + count == letters.len() && silent(from))
        };
        let anywhere = || by_letter[number(letter)].iter().find_map(fits);
        if let Some((count, (from, to))) = start.or_else(end).or_else(anywhere) {
            all.extend(to.chars());
            at += count;
            // The e is only there for the sound before it.
            if facts.silent_e
                && at == letters.len()
                && all.last() == Some(&'e')
                && from.ends_with('e')
            {
                all.pop();
            }
            continue;
        }
        let last = at + 1 == letters.len();
        match letter {
            'ä' if letters.get(at + 1) == Some(&'u') => {
                all.push('W');
                at += 1;
            }
            'ä' | 'é' => all.push('e'),
            'ß' => all.push('s'),
            // As in plane.
            'a' if facts.other_a
                && at + 3 == letters.len()
                && letters[at + 2] == 'e'
                && !vowel(at + 1) =>
            {
                all.push('e');
            }
            // It makes the vowel before it longer.
            'h' if at > 0 && !(vowel(at + 1) && !vowel(at - 1)) => {}
            'e' if facts.silent_e && last && all.iter().any(|&s| is_vowel(s)) => {}
            'y' if vowel(at + 1) && at + 2 < letters.len() => all.push('j'),
            'y' => all.push(facts.y),
            _ => all.push(letter),
        }
        at += 1;
    }
    all.dedup();
    all
}

/// Two sounds that are close to each other.
const CLOSE: &[&str] = &[
    "ei", "eö", "ea", "iü", "iy", "uo", "uü", "ao", "oö", "oQ", "yW", "AO", "AI",
];

fn swap(a: char, b: char) -> f32 {
    if a == b {
        return 0.;
    }
    if is_vowel(a) && is_vowel(b) {
        let close = CLOSE.iter().any(|c| c.contains(a) && c.contains(b));
        return if close { 0.15 } else { 0.3 };
    }
    let same = consonant(a) != 0 && consonant(a) == consonant(b);
    if same { 0.35 } else { 1. }
}

fn alone(sound: char) -> f32 {
    match sound {
        'h' => 0.2,
        s if is_vowel(s) => 0.5,
        _ => 1.,
    }
}

/// How different they sound. 1 is another consonant.
fn distance(a: &[char], b: &[char]) -> f32 {
    let mut line = vec![0.; b.len() + 1];
    for (at, &sound) in b.iter().enumerate() {
        line[at + 1] = line[at] + alone(sound);
    }
    for &one in a {
        let mut corner = line[0];
        line[0] += alone(one);
        for (at, &other) in b.iter().enumerate() {
            let swapped = corner + swap(one, other);
            corner = line[at + 1];
            line[at + 1] = swapped
                .min(corner + alone(one))
                .min(line[at] + alone(other));
        }
    }
    line[b.len()]
}

/// The words of a list in the order of their consonants. It takes a moment to
/// make, so that happens when someone needs it.
#[derive(Debug, Default)]
pub struct Sounds(Vec<(u64, u32)>);

impl Sounds {
    /// From the words and their numbers.
    pub fn new<'a>(language: Language, words: impl Iterator<Item = (u32, &'a str)>) -> Self {
        let mut all: Vec<_> = words
            .map(|(id, word)| (key(&sounds(language, word)), id))
            .collect();
        all.sort_unstable();
        Self(all)
    }

    fn with(&self, key: u64) -> impl Iterator<Item = u32> + '_ {
        let start = self.0.partition_point(|(k, _)| *k < key);
        let rest = self.0[start..].iter();
        rest.take_while(move |(k, _)| *k == key).map(|(_, id)| *id)
    }
}

/// Those of a list that sound like this word, with a score for each, in no order.
pub fn alike(words: &Words, language: Language, word: &str) -> Vec<(f32, String)> {
    let heard = sounds(language, word);
    let ids = words.sounds(language).with(key(&heard));
    let ids = ids.filter_map(|id| words.numbered(id));
    let small = word.to_lowercase();
    let same = |other: &str| {
        // Where nouns have a capital, it makes another word.
        other == word || !language.facts().nouns && other.to_lowercase() == small
    };
    ids.filter(|&id| words.may_suggest(id) && !same(words.text(id)))
        .filter_map(|id| {
            let far = distance(&heard, &sounds(language, words.text(id)));
            let score = f32::from(words.common(id)) * 0.25 - far * 100.;
            (far <= FARTHEST).then(|| (score, words.text(id).to_owned()))
        })
        .collect()
}

/// Those someone added sound like it. There are few, and they are likely what
/// was meant, so they may be further away.
pub fn alike_added(added: &[String], languages: &[Language], word: &str) -> Vec<String> {
    let mut found: Vec<(f32, &String)> = Vec::new();
    let mut seen = HashSet::new();
    for &language in languages {
        let heard = sounds(language, word);
        for added in added.iter().filter(|a| *a != word) {
            let sounds = sounds(language, added);
            let longest = heard.len().max(sounds.len()) as f32;
            let far = distance(&heard, &sounds);
            if far <= 0.2 + 0.15 * longest {
                found.push((far, added));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.retain(|(_, word)| seen.insert(*word));
    found.into_iter().map(|(_, word)| word.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn far(language: Language, a: &str, b: &str) -> f32 {
        let (a, b) = (sounds(language, a), sounds(language, b));
        if key(&a) == key(&b) {
            distance(&a, &b)
        } else {
            9.
        }
    }

    #[test]
    fn words_that_sound_the_same_are_close() {
        use Language::{English, German};
        for (language, a, b) in [
            (English, "their", "there"),
            (English, "they're", "there"),
            (English, "write", "right"),
            (English, "knight", "night"),
            (English, "whether", "weather"),
            (English, "piece", "peace"),
            (English, "sell", "cell"),
            (English, "two", "too"),
            (English, "would", "wood"),
            (English, "hour", "our"),
            (English, "cloud", "Claude"),
            (German, "seid", "seit"),
            (German, "das", "dass"),
            (German, "wahr", "war"),
            (German, "Meer", "mehr"),
            (German, "viel", "fiel"),
            (German, "Seite", "Saite"),
            (German, "Stadt", "statt"),
            (German, "Lerche", "Lärche"),
            (German, "Rad", "Rat"),
            (German, "Meier", "Mayer"),
            (German, "Häute", "heute"),
            (English, "plain", "plane"),
            (English, "hear", "here"),
        ] {
            let far = far(language, a, b);
            assert!(far <= 0.35, "{a} and {b}: {far}");
        }
    }

    #[test]
    fn others_are_not() {
        use Language::{English, German};
        for (language, a, b) in [
            (English, "there", "three"),
            (English, "cloud", "called"),
            (English, "house", "mouse"),
            (German, "Haus", "Maus"),
            (German, "Hase", "Hose Hose"),
            (German, "Tisch", "Tasse"),
        ] {
            let far = far(language, a, b);
            assert!(far > FARTHEST, "{a} and {b}: {far}");
        }
    }

    #[test]
    fn added_words_may_be_further_away() {
        let added = ["Hyprland", "Yappr", "Vectrum"].map(str::to_owned);
        let both = [Language::German, Language::English];
        for (heard, meant) in [
            ("Hyperland", "Hyprland"),
            ("Yapper", "Yappr"),
            ("Japper", "Yappr"),
            ("Rectrum", "Vectrum"),
        ] {
            let found = alike_added(&added, &both, heard);
            assert_eq!(found.first().map(String::as_str), Some(meant), "{heard}");
        }
        assert!(alike_added(&added, &both, "Kaffee").is_empty());
        assert!(alike_added(&added, &both, "a").is_empty());
    }

    #[test]
    fn odd_words_are_no_problem() {
        for word in [
            "",
            "'",
            "h",
            "e",
            "ch",
            "gh",
            "xxxxxxxxxxxxxxxxxxxxxx",
            "日本",
        ] {
            for language in [Language::English, Language::German] {
                let sounds = sounds(language, word);
                key(&sounds);
                assert_eq!(distance(&sounds, &sounds), 0.);
            }
        }
    }
}
