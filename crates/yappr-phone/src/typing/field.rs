//! What kind of text field it is, from the numbers Android describes it with.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[default]
    Text,
    Email,
    Web,
    Number,
    Phone,
    Password,
    /// A password of digits only.
    Pin,
    /// It isn't a real text field, such as a terminal. It gets single keys.
    Plain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Capitals {
    #[default]
    None,
    Sentences,
    Words,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Field {
    pub kind: Kind,
    pub capitals: Capitals,
    /// Whether words are put together and suggested here.
    pub suggest: bool,
    pub correct: bool,
    /// Whether anything typed here may be remembered.
    pub learn: bool,
}

// From android.text.InputType.
const CLASS: u32 = 0xf;
const VARIATION: u32 = 0xff0;
const ALL_CAPITALS: u32 = 0x1000;
const WORDS: u32 = 0x2000;
const SENTENCES: u32 = 0x4000;
const NO_SUGGESTIONS: u32 = 0x8_0000;
// From android.view.inputmethod.EditorInfo.
const NOTHING_REMEMBERED: u32 = 0x100_0000;

impl Field {
    pub fn from_android(input: u32, options: u32) -> Self {
        let variation = input & VARIATION;
        let kind = match (input & CLASS, variation) {
            (0, _) => Kind::Plain,
            (2, 0x10) => Kind::Pin,
            (2 | 4, _) => Kind::Number,
            (3, _) => Kind::Phone,
            (_, 0x80 | 0x90 | 0xe0) => Kind::Password,
            (_, 0x20 | 0xd0) => Kind::Email,
            (_, 0x10) => Kind::Web,
            _ => Kind::Text,
        };
        // Lists that filter while you type complete words themselves.
        let suggest = kind == Kind::Text && input & NO_SUGGESTIONS == 0 && variation != 0xb0;
        let capitals = match kind {
            Kind::Text if input & ALL_CAPITALS != 0 => Capitals::All,
            Kind::Text if input & WORDS != 0 => Capitals::Words,
            Kind::Text if input & SENTENCES != 0 => Capitals::Sentences,
            _ => Capitals::None,
        };
        Self {
            kind,
            capitals,
            suggest,
            // Names of people and streets are no mistakes.
            correct: suggest && !matches!(variation, 0x60 | 0x70),
            learn: suggest && options & NOTHING_REMEMBERED == 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_learned_from_passwords_addresses_and_private_tabs() {
        for (input, options, kind) in [
            (0x81, 0, Kind::Password),
            (0x91, 0, Kind::Password),
            (0xe1, 0, Kind::Password),
            (0x12, 0, Kind::Pin),
            (0x21, 0, Kind::Email),
            (0xd1, 0, Kind::Email),
            (0x11, 0, Kind::Web),
            (0x3, 0, Kind::Phone),
            (0x0, 0, Kind::Plain),
            (0x8_0001, 0, Kind::Text),
            (0x4001, NOTHING_REMEMBERED, Kind::Text),
        ] {
            let field = Field::from_android(input, options);
            assert_eq!(field.kind, kind, "{input:x}");
            assert!(!field.learn, "{input:x}");
        }
        assert!(Field::from_android(0x4001, 0).learn);
    }

    #[test]
    fn names_are_suggested_but_not_corrected() {
        let field = Field::from_android(0x2061, 0);
        assert!(field.suggest && !field.correct);
        assert_eq!(field.capitals, Capitals::Words);
    }
}
