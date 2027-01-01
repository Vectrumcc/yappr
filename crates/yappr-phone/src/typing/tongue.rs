//! Which language a text is in. Each word is more or less likely in each of
//! them, and one it doesn't know still looks like one of them by its letters.
//! People rarely change the language in the middle of a sentence, sometimes after
//! one, and often use a word of the other.

use super::{guess::with_capital, languages::Language, words::Words};

/// How likely it is that the language changes after a word, and after a sentence.
const AFTER_WORD: f32 = 0.003;
const AFTER_SENTENCE: f32 = 0.3;
/// How often a word is one of the other language.
const BORROWED: f32 = 0.03;
/// How often one isn't in the list, as a logarithm.
const NOT_LISTED: f32 = -2.;
/// What it says if it's written without a capital there, or with one.
const NO_CAPITAL: f32 = -0.7;
const ODD_CAPITAL: f32 = -2.5;
/// How common words such as l' are where there are any, as in the lists.
const ELISION: f32 = 165.;
/// So many words before the cursor are looked at.
const MOST_WORDS: usize = 60;

pub fn in_word(letter: char) -> bool {
    letter.is_alphabetic() || letter == '\''
}

pub fn ends_sentence(letter: char) -> bool {
    ".!?…\n".contains(letter)
}

/// The logarithm of how likely a word is, from how common it is in the lists.
pub fn logarithm(common: f32) -> f32 {
    0.085 * (common - 82.) - 15.2
}

/// How common a word of this likelihood would be.
pub fn steps(logarithm: f32) -> f32 {
    82. + (logarithm + 15.2) / 0.085
}

/// How likely someone writes this word in this language, as a logarithm.
fn likely((language, words): (Language, &Words), word: &str, begins: bool) -> f32 {
    if language.is_elision(word) {
        return logarithm(ELISION);
    }
    let word = word.trim_matches('\'');
    let shouted = word.chars().count() > 1 && !word.chars().any(char::is_lowercase);
    let known = words.spellings(word).map(|id| {
        let text = words.text(id);
        let same = shouted || text == word || begins && with_capital(text) == word;
        let odd = match word.chars().any(char::is_uppercase) {
            _ if same => 0.,
            true => ODD_CAPITAL,
            false => NO_CAPITAL,
        };
        logarithm(words.common(id).into()) + odd
    });
    known.max_by(f32::total_cmp).unwrap_or_else(|| {
        let (short, rest) = language.shortened(word);
        if short.is_empty() {
            unknown(words, word)
        } else {
            likely((language, words), rest, false)
        }
    })
}

/// The same for a word that isn't in the list.
pub fn unknown(words: &Words, word: &str) -> f32 {
    NOT_LISTED + words.letters().likely(word)
}

/// Changes the language with this likelihood.
fn change(all: &mut [f32], chance: f32) {
    let others = (all.len() - 1).max(1) as f32;
    let sum: f32 = all.iter().sum();
    for one in all {
        *one = *one * (1. - chance) + (sum - *one) * chance / others;
    }
}

fn normal(all: &mut [f32]) {
    let sum: f32 = all.iter().sum();
    all.iter_mut().for_each(|one| *one /= sum);
}

/// How likely each language is after this text, together 1. `first` is the same
/// before it.
pub fn after(lists: &[(Language, &Words)], first: &[f32], text: &str) -> Vec<f32> {
    let mut all = first.to_vec();
    let pieces: Vec<&str> = text.split_inclusive(|c| !in_word(c)).collect();
    let pieces = &pieces[pieces.len().saturating_sub(MOST_WORDS)..];
    let mut begins = true;
    let mut changed = true;
    for piece in pieces {
        let word = piece.trim_end_matches(|c| !in_word(c));
        if !word.trim_matches('\'').is_empty() {
            if !changed {
                change(&mut all, AFTER_WORD);
            }
            changed = false;
            let likely: Vec<f32> = lists.iter().map(|&l| likely(l, word, begins)).collect();
            let most = likely.iter().copied().fold(f32::MIN, f32::max);
            for (one, likely) in all.iter_mut().zip(likely) {
                // In every language someone may borrow the word.
                let here = (likely - most).exp();
                *one *= here * (1. - BORROWED) + BORROWED;
            }
            normal(&mut all);
            begins = false;
        }
        if piece.ends_with(ends_sentence) && !begins {
            change(&mut all, AFTER_SENTENCE);
            begins = true;
            changed = true;
        }
    }
    all
}

/// How many kinds of letters there are: those of the alphabet, the German ones,
/// any other, and none for the beginning and the end.
const KINDS: usize = 32;

fn kind(letter: char) -> usize {
    match letter {
        'a'..='z' => letter as usize - 'a' as usize + 1,
        'ä' => 27,
        'ö' => 28,
        'ü' => 29,
        'ß' => 30,
        _ => 31,
    }
}

/// Which letters follow which in the words of a language.
#[derive(Debug)]
pub struct Letters(Vec<f32>);

impl Letters {
    pub fn new<'a>(words: impl Iterator<Item = (&'a str, u8)>) -> Self {
        let mut three = vec![0_f32; KINDS * KINDS * KINDS];
        let mut two = vec![0_f32; KINDS * KINDS];
        for (word, common) in words {
            let weight = f32::from(common) / 100.;
            Self::each(word, |a, b, c| {
                three[(a * KINDS + b) * KINDS + c] += weight;
                two[b * KINDS + c] += weight;
            });
        }
        for after in two.chunks_mut(KINDS) {
            let sum: f32 = after.iter().sum();
            for one in after {
                *one = (*one + 0.5) / (sum + 0.5 * KINDS as f32);
            }
        }
        for (before, after) in three.chunks_mut(KINDS).enumerate() {
            let sum: f32 = after.iter().sum();
            let two = &two[before % KINDS * KINDS..][..KINDS];
            for (one, two) in after.iter_mut().zip(two) {
                *one = ((*one + 8. * two) / (sum + 8.)).ln();
            }
        }
        Self(three)
    }

    fn each(word: &str, mut with: impl FnMut(usize, usize, usize)) {
        let (mut a, mut b) = (0, 0);
        let small = word.chars().flat_map(char::to_lowercase);
        for c in small.map(kind).chain([0]) {
            with(a, b, c);
            (a, b) = (b, c);
        }
    }

    /// How likely a word has just these letters, as a logarithm.
    pub fn likely(&self, word: &str) -> f32 {
        let mut all = 0.;
        Self::each(word, |a, b, c| all += self.0[(a * KINDS + b) * KINDS + c]);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(language: &str) -> Words {
        let file = format!("{}/words/{language}.txt", env!("CARGO_MANIFEST_DIR"));
        Words::read(&std::fs::read_to_string(file).unwrap())
    }

    /// How sure it is that a text is German.
    fn german(text: &str) -> f32 {
        static LISTS: std::sync::OnceLock<[Words; 2]> = std::sync::OnceLock::new();
        let [de, en] = LISTS.get_or_init(|| ["de", "en"].map(list));
        let lists = [(Language::German, de), (Language::English, en)];
        after(&lists, &[0.5, 0.5], text)[0]
    }

    #[test]
    fn a_few_words_are_enough() {
        for text in [
            "ich habe ",
            "das ist ",
            "hi peter, hast du ",
            "in der hand ",
            "kommst du ",
        ] {
            assert!(german(text) > 0.8, "{text}: {}", german(text));
        }
        for text in ["i have ", "this is ", "hi peter, did you ", "in the hand "] {
            assert!(german(text) < 0.05, "{text}: {}", german(text));
        }
    }

    #[test]
    fn words_of_both_say_little() {
        for text in ["", "in ", "so ", "ok "] {
            assert!(
                (0.1..0.9).contains(&german(text)),
                "{text}: {}",
                german(text)
            );
        }
    }

    #[test]
    fn a_borrowed_word_changes_nothing_but_several_do() {
        assert!(german("ich finde das nice ") > 0.9);
        assert!(german("ich habe morgen ein meeting ") > 0.95);
        assert!(german("ich finde das but this is not what we ") < 0.1);
        assert!(german("das haus ist schön. this is ") < 0.2);
    }

    #[test]
    fn unknown_words_look_like_their_language() {
        for word in ["schwurbelungen", "vergnügtheitsgrad", "nciht"] {
            assert!(german(&format!("{word} ")) > 0.6, "{word}");
        }
        for word in ["thoughtlessnessy", "throughly"] {
            assert!(german(&format!("{word} ")) < 0.4, "{word}");
        }
    }
}
