//! Which way the text takes into the focused app on GNOME, and when the next
//! one may be tried.
//!
//! First straight into the text field, then with a keyboard that pastes, and
//! at the end the text stays on the clipboard. The next way is only tried
//! when the one before certainly inserted nothing.

use super::{fields::Focus, keyboard::Keyboard, memory::Memory};
use crate::{
    insert::{Environment, Outcome, for_app, tools::Keys},
    settings::Insert,
};
use async_io::block_on;
use std::time::Duration;

/// How one way went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tried {
    Done,
    /// The app got nothing, for certain. The words are for the log.
    Nothing(String),
    /// The text may be there or not. Nothing else may insert it now.
    Unsure(String),
}

/// The ways themselves. A trait because their order is what matters, and that
/// can be tested without a desktop.
trait Ways {
    fn insert_in_field(&mut self, text: &str) -> Tried;
    /// Makes sure that keys can be pressed. May ask the user.
    fn get_keyboard(&mut self) -> Result<(), String>;
    fn copy(&mut self, text: &str) -> Result<(), String>;
    fn press_paste(&mut self) -> Tried;
}

fn insert(ways: &mut dyn Ways, text: &str, how: Insert) -> Outcome {
    // "Pasting" is for apps where the first way doesn't work well.
    let mut may_paste = true;
    if how == Insert::Type {
        match ways.insert_in_field(text) {
            Tried::Done => return Outcome::Inserted,
            Tried::Nothing(why) => log::debug!("not into the text field: {why}"),
            Tried::Unsure(why) => {
                log::warn!("the text may be missing: {why}");
                may_paste = false;
            }
        }
    }
    if may_paste && let Err(e) = ways.get_keyboard() {
        log::info!("no keyboard to paste with: {e}");
        may_paste = false;
    }
    if let Err(e) = ways.copy(text) {
        log::warn!("{e}");
        return Outcome::Failed;
    }
    if !may_paste {
        return Outcome::Copied;
    }
    match ways.press_paste() {
        // The text stays on the clipboard. An app never says whether it
        // really pasted, and saving what was there before would take the
        // keyboard away from it a second time.
        Tried::Done => Outcome::Inserted,
        Tried::Nothing(why) | Tried::Unsure(why) => {
            log::warn!("it can't be pasted: {why}");
            Outcome::Copied
        }
    }
}

/// `wl-copy` briefly opens a window on GNOME, because only the app with the
/// keyboard may copy. The other app needs it back before the paste.
const BEFORE_PASTE: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Gnome {
    memory: Memory,
    /// Kept only if GNOME would ask again for a new one.
    keyboard: Option<Keyboard>,
}

impl Gnome {
    pub fn new(memory: Memory) -> Self {
        Self {
            memory,
            keyboard: None,
        }
    }

    pub fn insert(
        &mut self,
        environment: &Environment,
        text: &str,
        how: Insert,
        // It has line breaks that must not run anything in a terminal. Putting
        // it into a text field never presses a key.
        lines: bool,
        copy: &dyn Fn(&str) -> Result<(), String>,
    ) -> Outcome {
        let mut ways = Real {
            environment,
            memory: &self.memory,
            keyboard: self.keyboard.take(),
            keys: Keys::chosen(how),
            lines,
            terminal: None,
            copy,
        };
        let outcome = insert(&mut ways, text, how);
        self.keyboard = ways.keyboard.and_then(|keyboard| {
            if keyboard.remembered {
                block_on(keyboard.close());
                None
            } else {
                Some(keyboard)
            }
        });
        outcome
    }
}

struct Real<'a> {
    environment: &'a Environment,
    memory: &'a Memory,
    keyboard: Option<Keyboard>,
    /// What the focused app pastes with. `None` until someone looked, unless
    /// the user chose the keys.
    keys: Option<Keys>,
    /// See [`Gnome::insert`].
    lines: bool,
    /// Whether the focused app is one. `None` if nobody looked or knows.
    terminal: Option<bool>,
    copy: &'a dyn Fn(&str) -> Result<(), String>,
}

impl Ways for Real<'_> {
    fn insert_in_field(&mut self, text: &str) -> Tried {
        block_on(async {
            match Focus::find(self.environment).await {
                Ok(focus) => {
                    self.terminal = Some(focus.terminal);
                    self.keys = Some(Keys::usual(focus.terminal));
                    focus.insert(text).await
                }
                Err(e) => {
                    self.keys = Some(Keys::usual(false));
                    Tried::Nothing(e)
                }
            }
        })
    }

    fn get_keyboard(&mut self) -> Result<(), String> {
        if self.memory.get().no_keyboard {
            return Err("the user doesn't want that".into());
        }
        block_on(async {
            if self.keys.is_none() || (self.lines && self.terminal.is_none()) {
                // Before a question takes the keyboard away from the app.
                let focus = Focus::find(self.environment).await;
                self.terminal = focus.ok().map(|f| f.terminal);
                let usual = Keys::usual(self.terminal.unwrap_or(false));
                self.keys.get_or_insert(usual);
            }
            if let Some(keyboard) = self.keyboard.take()
                && keyboard.is_open().await
            {
                self.keyboard = Some(keyboard);
                return Ok(());
            }
            self.keyboard = Some(Keyboard::open(self.environment, self.memory).await?);
            Ok(())
        })
    }

    fn copy(&mut self, text: &str) -> Result<(), String> {
        if !self.lines {
            return (self.copy)(text);
        }
        let keys = self.keys.unwrap_or(Keys::usual(false));
        (self.copy)(&for_app(text, keys, self.terminal))
    }

    fn press_paste(&mut self) -> Tried {
        let Some(keyboard) = &self.keyboard else {
            return Tried::Nothing("there is no keyboard".into());
        };
        std::thread::sleep(BEFORE_PASTE);
        block_on(keyboard.paste(self.keys.unwrap_or(Keys::usual(false))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Follows a script and writes down where the text went.
    struct Fake {
        field: Tried,
        keyboard: Result<(), String>,
        copy: Result<(), String>,
        paste: Tried,
        steps: Vec<&'static str>,
        clipboard: Option<String>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                field: nothing(),
                keyboard: Ok(()),
                copy: Ok(()),
                paste: Tried::Done,
                steps: Vec::new(),
                clipboard: None,
            }
        }
    }

    impl Ways for Fake {
        fn insert_in_field(&mut self, _: &str) -> Tried {
            self.steps.push("field");
            self.field.clone()
        }
        fn get_keyboard(&mut self) -> Result<(), String> {
            self.steps.push("keyboard");
            self.keyboard.clone()
        }
        fn copy(&mut self, text: &str) -> Result<(), String> {
            self.steps.push("copy");
            self.copy.clone()?;
            self.clipboard = Some(text.to_owned());
            Ok(())
        }
        fn press_paste(&mut self) -> Tried {
            self.steps.push("paste");
            self.paste.clone()
        }
    }

    fn nothing() -> Tried {
        Tried::Nothing("no".into())
    }
    fn unsure() -> Tried {
        Tried::Unsure("lost".into())
    }

    #[test]
    fn the_text_field_comes_first_and_is_enough() {
        let mut ways = Fake {
            field: Tried::Done,
            ..Fake::default()
        };
        assert_eq!(insert(&mut ways, "hi", Insert::Type), Outcome::Inserted);
        assert_eq!(ways.steps, ["field"]);
        assert_eq!(ways.clipboard, None, "the clipboard is left alone");
    }

    #[test]
    fn without_a_field_it_is_pasted() {
        let mut ways = Fake::default();
        assert_eq!(insert(&mut ways, "hi", Insert::Type), Outcome::Inserted);
        assert_eq!(ways.steps, ["field", "keyboard", "copy", "paste"]);
    }

    #[test]
    fn choosing_to_paste_skips_the_field() {
        let mut ways = Fake {
            field: Tried::Done,
            ..Fake::default()
        };
        assert_eq!(insert(&mut ways, "hi", Insert::Paste), Outcome::Inserted);
        assert_eq!(ways.steps, ["keyboard", "copy", "paste"]);
    }

    #[test]
    fn a_text_that_may_have_arrived_is_never_inserted_again() {
        let mut ways = Fake {
            field: unsure(),
            ..Fake::default()
        };
        assert_eq!(insert(&mut ways, "hi", Insert::Type), Outcome::Copied);
        assert_eq!(ways.steps, ["field", "copy"]);
        assert_eq!(ways.clipboard.as_deref(), Some("hi"));
    }

    #[test]
    fn without_a_keyboard_the_text_is_on_the_clipboard() {
        let mut ways = Fake {
            keyboard: Err("declined".into()),
            ..Fake::default()
        };
        assert_eq!(insert(&mut ways, "hi", Insert::Type), Outcome::Copied);
        assert_eq!(ways.steps, ["field", "keyboard", "copy"]);
        assert_eq!(ways.clipboard.as_deref(), Some("hi"));
    }

    #[test]
    fn every_way_to_end_inserts_at_most_once_and_loses_nothing() {
        let tried = [Tried::Done, nothing(), unsure()];
        let results = [Ok(()), Err("no".to_owned())];
        for how in [Insert::Type, Insert::Paste] {
            for field in &tried {
                for paste in &tried {
                    for keyboard in &results {
                        for copy in &results {
                            let mut ways = Fake {
                                field: field.clone(),
                                keyboard: keyboard.clone(),
                                copy: copy.clone(),
                                paste: paste.clone(),
                                ..Fake::default()
                            };
                            let outcome = insert(&mut ways, "hi", how);
                            let steps = &ways.steps;
                            // How often the text may have reached the app.
                            let arrived = [("field", field), ("paste", paste)]
                                .iter()
                                .filter(|(step, went)| {
                                    steps.contains(step) && !matches!(went, Tried::Nothing(_))
                                })
                                .count();
                            assert!(arrived <= 1, "{steps:?}");
                            let on_clipboard = ways.clipboard.is_some();
                            match outcome {
                                Outcome::Inserted => assert_eq!(arrived, 1, "{steps:?}"),
                                Outcome::Copied => assert!(on_clipboard, "{steps:?}"),
                                Outcome::OnClipboard => panic!("nobody chose that"),
                                // The app then keeps it in the history.
                                Outcome::Failed => assert!(copy.is_err(), "{steps:?}"),
                            }
                        }
                    }
                }
            }
        }
    }
}
