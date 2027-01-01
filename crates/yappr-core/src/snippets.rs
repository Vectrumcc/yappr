//! Snippets: a few words that stand for a whole text. Say "my address" and get
//! the address.
//!
//! A snippet counts only when it's all that was said. "I'll send it to my
//! address" is an ordinary sentence, and nobody could tell from the words alone
//! whether it's meant as one. It also means that "my address" and "my address
//! at work" never get in each other's way.
//!
//! [`write`] is the only door, used once per text on the computer that writes
//! it. Its texts are private: they never go into a log or to another computer.

use crate::{
    settings::{Snippet, Vocabulary},
    vocab,
};
use icu_normalizer::ComposingNormalizerBorrowed;
use std::borrow::Cow;

/// What gets written for a text that was heard.
#[derive(Clone, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    /// It's a snippet, so nothing may change it anymore.
    pub snippet: bool,
}

/// The text of a snippet, or what was heard with its words corrected.
pub fn write(vocabulary: &Vocabulary, heard: &str) -> Written {
    if let Some(written) = whole(vocabulary, heard) {
        return written;
    }
    let text = vocab::apply(vocabulary, heard).text;
    // A name in it may only be right now: "my hyper land keys".
    whole(vocabulary, &text).unwrap_or(Written {
        text,
        snippet: false,
    })
}

fn whole(vocabulary: &Vocabulary, said: &str) -> Option<Written> {
    if !vocabulary.enabled || vocabulary.snippets.is_empty() {
        return None;
    }
    let snippet = find(&vocabulary.snippets, said)?;
    Some(Written {
        text: snippet.text.clone(),
        snippet: true,
    })
}

/// The snippet with this name. The first one, if someone wrote two of them into
/// the settings file.
pub fn find<'a>(snippets: &'a [Snippet], name: &str) -> Option<&'a Snippet> {
    let said = sound(name);
    let mut usable = snippets.iter().filter(|s| !s.text.is_empty());
    usable.find(|s| !said.is_empty() && sound(&s.name) == said)
}

/// What is left of a name when everything goes that nobody can hear: case,
/// spaces and punctuation. Models write "My address.", and one and the same
/// word as "E-Mail", "Email" or "e mail".
pub fn sound(name: &str) -> String {
    // An "ü" can be one character or a "u" with dots after it.
    let name = ComposingNormalizerBorrowed::new_nfc().normalize(name);
    let small = name.to_lowercase().replace('ß', "ss");
    // These are spoken, and "C" isn't "C++".
    let spoken = |c: char| c.is_alphanumeric() || "+#@&%$€£".contains(c);
    small.chars().filter(|c| spoken(*c)).collect()
}

/// A text the way it's kept: with one kind of line break, none of them at the
/// start or the end, and nothing that would press keys in a terminal.
pub fn tidy(text: &str) -> String {
    let text = text
        .replace("\r\n", "\n")
        .replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n");
    let fine = |c: &char| matches!(c, '\n' | '\t') || !c.is_control();
    let text: String = text.chars().filter(fine).collect();
    text.trim_matches('\n').to_owned()
}

/// Whether typing this would press Enter or Tab. That can send a message, run
/// a command or leave the field.
pub fn presses_keys(text: &str) -> bool {
    text.contains(['\n', '\t'])
}

/// The same text without any of that, for terminals.
pub fn on_one_line(text: &str) -> Cow<'_, str> {
    if !presses_keys(text) {
        return text.into();
    }
    let parts = text.split(['\n', '\t']).map(str::trim);
    let parts: Vec<_> = parts.filter(|p| !p.is_empty()).collect();
    parts.join(" ").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Replacement;

    const ADDRESS: &str = "Ada Example\n1 Hyperland Road\n\n12345 K8 Town";

    fn vocabulary(snippets: &[(&str, &str)]) -> Vocabulary {
        Vocabulary {
            snippets: snippets
                .iter()
                .map(|(name, text)| Snippet {
                    name: (*name).into(),
                    text: (*text).into(),
                })
                .collect(),
            ..Vocabulary::default()
        }
    }

    fn check(vocabulary: &Vocabulary, heard: &str, text: &str, snippet: bool) {
        let written = write(vocabulary, heard);
        assert_eq!(written.text, text, "{heard}");
        assert_eq!(written.snippet, snippet, "{heard}");
    }

    #[test]
    fn a_snippet_is_found_however_the_model_writes_it() {
        let v = vocabulary(&[("my address", ADDRESS), ("E-Mail", "ada@example.org")]);
        for heard in [
            "my address",
            "My address.",
            " My Address! ",
            "“My address.”",
            "my, address …",
            "MY ADDRESS",
            "My-address?",
        ] {
            check(&v, heard, ADDRESS, true);
        }
        for heard in ["Email.", "e mail", "E-mail", "E–Mail"] {
            check(&v, heard, "ada@example.org", true);
        }
    }

    #[test]
    fn ordinary_sentences_stay_as_they_are() {
        let v = vocabulary(&[("my address", ADDRESS), ("thanks", "Thank you very much")]);
        for heard in [
            "Send it to my address.",
            "My address is new.",
            "My address. My address.",
            "My addresses.",
            "Thanks, see you tomorrow.",
            "address",
            "",
            " … ",
        ] {
            check(&v, heard, heard, false);
        }
    }

    #[test]
    fn german_names_work_with_every_kind_of_umlaut() {
        let v = vocabulary(&[
            ("schöne Grüße", "Mit freundlichen Grüßen\nAda"),
            // With dots of their own, as some keyboards and files have them.
            ("U\u{308}bliche A\u{308}nderung", "wie immer"),
        ]);
        let greeting = "Mit freundlichen Grüßen\nAda";
        check(&v, "Schöne Grüße.", greeting, true);
        check(&v, "SCHÖNE GRÜSSE", greeting, true);
        check(&v, "scho\u{308}ne Gru\u{308}ße", greeting, true);
        check(&v, "Übliche Änderung!", "wie immer", true);
        // Another word, not another spelling.
        check(&v, "Schone Grüße", "Schone Grüße", false);
    }

    #[test]
    fn overlapping_names_do_not_get_in_each_others_way() {
        let v = vocabulary(&[
            ("my address", "home"),
            ("my address at work", "work"),
            ("work", "my address"),
            ("C", "sea"),
            ("C++", "see plus plus"),
        ]);
        check(&v, "My address.", "home", true);
        check(&v, "My address at work.", "work", true);
        check(&v, "C.", "sea", true);
        check(&v, "C++.", "see plus plus", true);
        // Its text is a name as well, and stays.
        check(&v, "Work.", "my address", true);
    }

    #[test]
    fn nothing_changes_the_text_of_a_snippet() {
        let mut v = vocabulary(&[("my address", ADDRESS)]);
        v.terms = vec!["Hyprland".into()];
        v.replacements = vec![Replacement {
            from: "k8".into(),
            to: "k8s".into(),
        }];
        check(&v, "K8 on hyperland", "k8s on Hyprland", false);
        check(&v, "My address.", ADDRESS, true);
    }

    #[test]
    fn a_misheard_name_is_corrected_first() {
        let mut v = vocabulary(&[("Hyprland keys", "SUPER + F8"), ("GUI", "window")]);
        v.terms = vec!["Hyprland".into()];
        v.replacements = vec![Replacement {
            from: "squi".into(),
            to: "GUI".into(),
        }];
        check(&v, "Hyperland keys.", "SUPER + F8", true);
        check(&v, "Squi.", "window", true);
    }

    #[test]
    fn a_name_that_is_a_misheard_word_itself_still_works() {
        let mut v = vocabulary(&[("hyperland", "as I said it")]);
        v.terms = vec!["Hyprland".into()];
        check(&v, "Hyperland.", "as I said it", true);
    }

    #[test]
    fn a_vocabulary_that_is_off_has_no_snippets() {
        let mut v = vocabulary(&[("my address", ADDRESS)]);
        v.enabled = false;
        check(&v, "My address.", "My address.", false);
    }

    #[test]
    fn unfinished_and_double_entries_of_the_file_do_no_harm() {
        let v = vocabulary(&[
            ("", "nothing"),
            ("...", "dots"),
            ("sign", ""),
            ("Sign", "first"),
            ("sign!", "second"),
        ]);
        check(&v, "", "", false);
        check(&v, "...", "...", false);
        check(&v, "Sign.", "first", true);
    }

    #[test]
    fn a_text_is_kept_without_what_would_press_keys() {
        assert_eq!(tidy("\r\n a\r\nb\rc \n\n"), " a\nb\nc ");
        assert_eq!(tidy("a\n\n\tb"), "a\n\n\tb");
        assert_eq!(tidy("a\u{1b}[201~b\u{7f}\u{2028}c"), "a[201~b\nc");
        assert_eq!(tidy("\n\n"), "");
    }

    #[test]
    fn one_line_has_every_word_of_all_of_them() {
        assert_eq!(
            on_one_line(ADDRESS),
            "Ada Example 1 Hyperland Road 12345 K8 Town"
        );
        assert_eq!(on_one_line(" a \n\n\tb"), "a b");
        assert_eq!(on_one_line(" as  it is "), " as  it is ");
    }
}
