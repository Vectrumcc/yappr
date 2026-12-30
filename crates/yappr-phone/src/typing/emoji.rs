//! What emoji are called, to find them and to suggest them.

use super::layout::plain;
use std::collections::HashMap;

/// So many are enough to look at.
const MOST_FOUND: usize = 60;

/// The emoji in one language.
#[derive(Debug, Default)]
pub struct Emoji {
    /// In the order of the keyboard, each with its name and what else it's found
    /// by, all in [`simple`] letters.
    all: Vec<(String, Vec<String>)>,
    /// Which one to suggest for a word in small letters.
    suggested: HashMap<String, String>,
}

/// So that nobody has to look for umlauts.
fn simple(text: &str) -> String {
    text.to_lowercase().chars().map(plain).collect()
}

/// Umlauts, as someone writes them who has no keys for them.
fn without_e(text: &str) -> String {
    text.replace("ae", "a")
        .replace("oe", "o")
        .replace("ue", "u")
}

/// How well a name fits one word of a search, from 0. Less is better.
fn fits(name: &str, wanted: &str, first: bool) -> Option<u32> {
    let mut words = name.split([' ', '-']);
    let part = || {
        name.split([' ', '-'])
            .skip(1)
            .any(|w| w.starts_with(wanted))
    };
    let place = if name == wanted {
        0
    } else if words.any(|w| w == wanted) {
        1
    } else if name.starts_with(wanted) {
        2
    } else if part() {
        3
    } else {
        return None;
    };
    // What it's called says more than what it has to do with.
    Some(place * 2 + u32::from(!first))
}

impl Emoji {
    /// Reads a list as `scripts/words.py` writes it.
    pub fn read(list: &str) -> Self {
        let mut read = Self::default();
        for (left, right) in list.lines().filter_map(|l| l.split_once('\t')) {
            if let Some(word) = left.strip_prefix('=') {
                read.suggested.insert(word.to_owned(), right.to_owned());
            } else {
                let names = right.split('|').map(simple).collect();
                read.all.push((left.to_owned(), names));
            }
        }
        read
    }

    pub fn for_word(&self, word: &str) -> Option<&str> {
        let sign = self.suggested.get(&word.to_lowercase())?;
        Some(sign.as_str())
    }

    /// Every word has to fit. The best come first, each with how well it fits and
    /// where it is on the keyboard.
    fn search(&self, wanted: &[String]) -> impl Iterator<Item = (u32, usize, &str)> {
        self.all
            .iter()
            .enumerate()
            .filter_map(|(at, (sign, names))| {
                let fit = |word: &str| {
                    let names = names.iter().enumerate();
                    names.filter_map(|(n, name)| fits(name, word, n == 0)).min()
                };
                // Some write gruen, but blue isn't blu.
                let best = |word: &String| fit(word).or_else(|| fit(&without_e(word)));
                let all: Option<Vec<u32>> = wanted.iter().map(best).collect();
                Some((all?.into_iter().sum(), at, sign.as_str()))
            })
    }
}

/// Looks in all languages at once.
pub fn search(lists: &[std::sync::Arc<Emoji>], query: &str) -> Vec<String> {
    let wanted: Vec<String> = query.split_whitespace().map(simple).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<_> = lists.iter().flat_map(|l| l.search(&wanted)).collect();
    found.sort_unstable();
    // What would be suggested for the word is what most people mean.
    let meant = lists.iter().filter_map(|l| l.for_word(query.trim()));
    let mut all: Vec<String> = Vec::new();
    for sign in meant.chain(found.iter().map(|(_, _, sign)| *sign)) {
        if all.len() < MOST_FOUND && !all.iter().any(|s| s == sign) {
            all.push(sign.to_owned());
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn list(language: &str) -> Arc<Emoji> {
        let root = env!("CARGO_MANIFEST_DIR");
        let file = format!("{root}/words/emoji-{language}.txt");
        Arc::new(Emoji::read(&std::fs::read_to_string(file).unwrap()))
    }

    #[test]
    fn emoji_are_found_by_what_people_call_them() {
        let both = [list("de"), list("en")];
        for (query, sign) in [
            ("pizza", "🍕"),
            ("Herz", "❤️"),
            ("heart", "❤️"),
            ("daumen", "👍"),
            ("thumbs up", "👍"),
            ("lach", "😀"),
            ("schmetterl", "🦋"),
            ("gruen herz", "💚"),
            ("grün herz", "💚"),
            ("germany", "🇩🇪"),
            ("österreich", "🇦🇹"),
            ("osterreich", "🇦🇹"),
        ] {
            let found = search(&both, query);
            let first = found.iter().take(12).any(|s| s == sign);
            assert!(first, "{query}: {found:?}");
        }
        assert_eq!(search(&both, "pizza")[0], "🍕");
        assert!(search(&both, "").is_empty());
        assert!(search(&both, "qqqq").is_empty());
        assert!(search(&both, "e").len() <= MOST_FOUND);
    }

    #[test]
    fn a_word_suggests_what_everyone_would_send() {
        let (english, german) = (list("en"), list("de"));
        assert_eq!(english.for_word("love"), Some("❤️"));
        assert_eq!(english.for_word("Pizza"), Some("🍕"));
        assert_eq!(german.for_word("Geburtstag"), Some("🎂"));
        assert_eq!(german.for_word("Haifisch"), None);
        for word in ["the", "and", "is", "in", "on", "to", "of", "my", "me", "it"] {
            assert_eq!(english.for_word(word), None, "{word}");
        }
        for word in [
            "der", "und", "ist", "in", "an", "zu", "von", "mein", "es", "das",
        ] {
            assert_eq!(german.for_word(word), None, "{word}");
        }
    }

    #[test]
    fn everything_suggested_is_on_the_keyboard() {
        let root = env!("CARGO_MANIFEST_DIR");
        let all = std::fs::read_to_string(format!("{root}/words/emoji.txt")).unwrap();
        let there: Vec<&str> = all.lines().filter_map(|l| l.split('\t').next()).collect();
        for language in ["en", "de"] {
            let list = list(language);
            assert!(list.suggested.values().all(|s| there.contains(&s.as_str())));
            assert!(list.all.len() > 1800, "{}", list.all.len());
        }
    }
}
