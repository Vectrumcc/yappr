//! What GNOME has already been asked, in a small file of its own.

use crate::paths::{Paths, write_private};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// Lets Yappr press keys again without asking. Works once: every use
    /// gives a new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<String>,
    /// The user doesn't want Yappr to press keys.
    pub no_keyboard: bool,
    /// GNOME knows Yappr's key and won't ask again.
    pub shortcut: bool,
}

/// Without a file nothing is remembered.
#[derive(Debug, Clone, Default)]
pub struct Memory(Option<PathBuf>);

/// Several threads change different parts of the file.
static CHANGING: Mutex<()> = Mutex::new(());

impl Memory {
    pub fn new(paths: &Paths) -> Self {
        Self(Some(paths.state.join("gnome.json")))
    }

    pub fn get(&self) -> Kept {
        let read = |file: &PathBuf| serde_json::from_slice(&std::fs::read(file).ok()?).ok();
        self.0.as_ref().and_then(read).unwrap_or_default()
    }

    pub fn change(&self, f: impl FnOnce(&mut Kept)) {
        let _guard = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        let before = self.get();
        let mut kept = before.clone();
        f(&mut kept);
        let Some(file) = self.0.as_ref().filter(|_| kept != before) else {
            return;
        };
        let written = serde_json::to_vec_pretty(&kept)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| write_private(file, &bytes));
        if let Err(e) = written {
            log::warn!("GNOME will ask again next time: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::testing::Temp;

    #[test]
    fn answers_are_remembered_and_can_be_damaged() {
        let temp = Temp::new();
        let memory = Memory::new(&temp.paths());
        assert_eq!(memory.get(), Kept::default());
        memory.change(|k| k.keyboard = Some("token".into()));
        memory.change(|k| k.shortcut = true);
        let kept = Memory::new(&temp.paths()).get();
        assert_eq!(kept.keyboard.as_deref(), Some("token"));
        assert!(kept.shortcut && !kept.no_keyboard);
        std::fs::write(temp.paths().state.join("gnome.json"), "{").unwrap();
        assert_eq!(memory.get(), Kept::default());
    }
}
