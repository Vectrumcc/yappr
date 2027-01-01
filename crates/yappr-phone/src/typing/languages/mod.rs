//! What the keyboard knows about each language, besides its lists of words. How
//! to add one is in `mobile/README.md`.

mod english;
mod french;
mod german;
mod spanish;

/// In the order in which the app offers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    German,
    French,
    Spanish,
}

/// Letters and what they sound like. A capital stands for a sound that has no
/// letter of its own, see [`super::sounds`]. A `<` at the end of the letters says
/// that e, i or y comes next, and a `_` that n, m and vowels don't.
pub type Rule = (&'static str, &'static str);

/// Everything that is different from one language to the next.
#[derive(Debug)]
pub struct Facts {
    /// As in the names of its lists.
    pub code: &'static str,
    /// What it calls itself.
    pub name: &'static str,
    /// What people call its keys: their first letters.
    pub keys: &'static str,
    /// A little more about them, for the settings.
    pub about_keys: &'static str,
    /// The letters. A row may have at most three fewer than the first one, and
    /// the last one leaves room for shift and delete.
    pub rows: [&'static str; 3],
    /// What holding a letter offers, the likeliest first, where that isn't what
    /// most have. [`DIGIT`] stands for the digit on the upper keys, which comes
    /// first without it.
    pub hold: &'static [(char, &'static str)],
    /// The second and the third row of the signs, and what holding one of them
    /// offers here, where that isn't what most have.
    pub signs: [&'static str; 2],
    pub hold_signs: &'static [(char, &'static str)],
    /// What holding the full stop offers after a word.
    pub stops: &'static [&'static str],
    /// The same in an address.
    pub endings: &'static [&'static str],
    /// Words that end with an apostrophe and stand before the next one without a
    /// space. `scripts/words.py` has the same.
    pub elisions: &'static [&'static str],
    /// The marks that have a space before them.
    pub apart: &'static str,
    /// How much likelier a word with an accent has to be than the same one without,
    /// if that is a word as well. Where many leave them out, it's less.
    pub accent_likelier: f32,
    /// How much likelier a correction has to be for an unknown word that has a
    /// capital in the middle of a sentence. It's a name, unless nouns have one.
    pub name_stays: f32,
    /// Nouns are written with a capital, so it makes another word.
    pub nouns: bool,
    /// People put words together that no list has.
    pub compounds: bool,
    pub sounds: Sounding,
}

/// How letters sound. In each list, the first that fits counts, so the longer
/// ones come first.
#[derive(Debug)]
pub struct Sounding {
    /// Words that don't sound like their letters.
    pub whole: &'static [Rule],
    pub anywhere: &'static [Rule],
    /// Those that are different at the beginning of a word, and at its end.
    pub starts: &'static [Rule],
    pub ends: &'static [Rule],
    /// The last e is silent, as in plane.
    pub silent_e: bool,
    /// It makes the a before it another one, as there.
    pub other_a: bool,
    /// What y is when it's no consonant.
    pub y: char,
}

/// Stands for the digit in [`Facts::hold`].
pub const DIGIT: char = '#';

/// What most languages have for [`Facts::hold`].
const HOLD: &[(char, &str)] = &[
    ('a', "àáâäæãå"),
    ('c', "çćč"),
    ('e', "éèêëę€"),
    ('i', "íìîïį"),
    ('l', "ł"),
    ('n', "ñń"),
    ('o', "óòôöœõø"),
    ('s', "ßśš"),
    ('u', "úùûü"),
    ('y', "ýÿ"),
    ('z', "žźż"),
];

/// The same for [`Facts::hold_signs`].
const HOLD_SIGNS: &[(char, &str)] = &[
    ('1', "¹½¼"),
    ('2', "²"),
    ('3', "³"),
    ('0', "°∅"),
    ('-', "–—·"),
    ('€', "$£¥"),
    ('$', "€£¥"),
    ('"', "„“”«»"),
    ('\'', "‚‘’‹›"),
    ('%', "‰"),
    ('=', "≠≈"),
    ('+', "±"),
    ('?', "¿"),
    ('!', "¡"),
];

/// The first list that has it says what it is.
fn find(sign: char, own: &[(char, &'static str)], most: &[(char, &'static str)]) -> &'static str {
    let found = own.iter().chain(most).find(|(s, _)| *s == sign);
    found.map_or("", |(_, offers)| offers)
}

impl Language {
    pub const ALL: [Self; 4] = [Self::English, Self::German, Self::French, Self::Spanish];

    pub fn facts(self) -> &'static Facts {
        match self {
            Self::English => &english::FACTS,
            Self::German => &german::FACTS,
            Self::French => &french::FACTS,
            Self::Spanish => &spanish::FACTS,
        }
    }

    pub fn code(self) -> &'static str {
        self.facts().code
    }

    /// Also from something longer, such as `de-AT`.
    pub fn from_code(code: &str) -> Option<Self> {
        let base = code.split(['-', '_']).next().unwrap_or_default();
        Self::ALL.into_iter().find(|l| l.code() == base)
    }

    pub fn name(self) -> &'static str {
        self.facts().name
    }

    pub fn keys(self) -> &'static str {
        self.facts().keys
    }

    pub fn hold(self, letter: char) -> &'static str {
        find(letter, self.facts().hold, HOLD)
    }

    pub fn hold_sign(self, sign: char) -> &'static str {
        find(sign, self.facts().hold_signs, HOLD_SIGNS)
    }

    /// Takes apart what French writes together, such as `l'` and `homme`.
    pub fn shortened(self, word: &str) -> (&str, &str) {
        if self.facts().elisions.is_empty() {
            return ("", word);
        }
        let end = word.find('\'').map_or(0, |at| at + 1);
        let (short, rest) = word.split_at(end);
        if self.is_elision(short) && rest.starts_with(char::is_alphabetic) {
            (short, rest)
        } else {
            ("", word)
        }
    }

    pub fn is_elision(self, word: &str) -> bool {
        let elisions = self.facts().elisions;
        !elisions.is_empty() && elisions.contains(&word.to_lowercase().as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_found_by_what_android_calls_it() {
        for (code, language) in [
            ("de-AT", Some(Language::German)),
            ("fr_CA", Some(Language::French)),
            ("es-419", Some(Language::Spanish)),
            ("en", Some(Language::English)),
            ("it", None),
            ("", None),
        ] {
            assert_eq!(Language::from_code(code), language, "{code}");
        }
    }

    #[test]
    fn what_french_puts_together_is_taken_apart() {
        for (word, parts) in [
            ("l'homme", ("l'", "homme")),
            ("Qu'elle", ("Qu'", "elle")),
            ("aujourd'hui", ("", "aujourd'hui")),
            ("l'", ("", "l'")),
            ("homme", ("", "homme")),
        ] {
            assert_eq!(Language::French.shortened(word), parts);
        }
        assert_eq!(Language::English.shortened("d'you"), ("", "d'you"));
    }

    /// Nobody would notice a list that has nothing to do with its language.
    #[test]
    fn every_language_has_its_lists_and_is_in_the_script() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/words");
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/words.py");
        let script = std::fs::read_to_string(script).unwrap();
        for language in Language::ALL {
            let code = language.code();
            for file in ["", "pairs-", "emoji-"] {
                let file = format!("{folder}/{file}{code}.txt");
                assert!(std::path::Path::new(&file).exists(), "{file}");
            }
            assert!(
                script.contains(&format!("    \"{code}\": Language(")),
                "{code}"
            );
            // Both split words the same way.
            let elisions = language.facts().elisions.join(" ");
            assert!(elisions.is_empty() || script.contains(&elisions), "{code}");
        }
    }
}
