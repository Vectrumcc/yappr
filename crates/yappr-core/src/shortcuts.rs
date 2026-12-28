//! The lines that connect a key to Yappr. They are only ever shown: the
//! user's Hyprland settings are never changed.
//!
//! Stopping when a combination is let go takes some care. People let go of
//! its keys in any order, and a plain `release` line only fires if the
//! modifiers are still held and nothing else was let go before the key. It
//! needs all of these:
//!
//! - `ignore_mods`: Super may be up before Space is.
//! - `transparent`: letting go of any other key, modifiers included, switches
//!   off all other lines for keys that are still held.
//! - `non_consuming`: without modifiers the line is about a plain Space, and
//!   would take that away from every app.
//! - Only stopping what was started, or every Space typed would run
//!   `yappr stop`.
//!
//! This is how Hyprland 0.55 to 0.57 do it, in `KeybindManager.cpp` and later
//! in `keybinds/`. Omarchy's `o.bind_hold` does all of it by itself.

use crate::{
    combination::Combination,
    settings::{Dictation, Press},
};
use regex::Regex;
use std::path::PathBuf;

/// Single keys that rarely do anything else. F9 is Omarchy's own dictation
/// key.
pub const KEYS: [&str; 5] = ["F8", "F9", "F10", "Insert", "Pause"];

impl Dictation {
    /// The key to talk with.
    pub fn combination(&self) -> Combination {
        Combination::parse(&self.key).unwrap_or_else(|_| {
            Combination::parse(&Self::default().key).expect("the default key is one")
        })
    }

    /// The key that cancels, chosen or not.
    pub fn cancel_combination(&self) -> Combination {
        let key = self.combination();
        let chosen = self.cancel_key.as_deref();
        chosen
            .and_then(|c| Combination::parse(c).ok())
            .filter(|c| *c != key)
            .unwrap_or_else(|| key.default_cancel())
    }

    /// Writes both keys the way everyone else expects them, for settings that
    /// were edited by hand.
    pub(crate) fn tidy_keys(&mut self) {
        if Combination::parse(&self.key).is_err() {
            log::warn!("the key in the settings isn't one; using the usual one");
        }
        self.key = self.combination().to_string();
        self.cancel_key = self
            .cancel_key
            .take()
            .and_then(|c| Combination::parse(&c).ok())
            .map(|c| c.to_string());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcuts {
    pub hold: String,
    pub once: String,
    pub cancel: String,
}

impl Shortcuts {
    pub fn new(dictation: &Dictation, omarchy: &Omarchy) -> Self {
        let (key, cancel) = (dictation.combination(), dictation.cancel_combination());
        let hold = if omarchy.helpers {
            hold_on_omarchy(&key)
        } else {
            hold(&key)
        };
        Self {
            hold: omarchy.freeing(&key) + &hold,
            once: omarchy.freeing(&key) + &tap(&key, "Yappr", "toggle", omarchy.helpers),
            cancel: omarchy.freeing(&cancel)
                + &tap(&cancel, "Cancel Yappr", "cancel", omarchy.helpers),
        }
    }

    pub fn for_press(&self, press: Press) -> &str {
        match press {
            Press::Hold => &self.hold,
            Press::Once => &self.once,
        }
    }
}

/// How a modifier on its own has to be pressed. Hyprland sees it as held or
/// not depending on the moment, so the lines can't ask for it.
///
/// AltGr is for typing @ and the like. It only counts once it was held for a
/// moment without another key, and still reaches the apps.
fn lone_options(key: &Combination) -> Option<&'static str> {
    if !key.is_lone_modifier() {
        None
    } else if key.key() == "ISO_Level3_Shift" {
        Some("{ ignore_mods = true, long_press = true, non_consuming = true }")
    } else {
        Some("{ ignore_mods = true }")
    }
}

fn hold_on_omarchy(key: &Combination) -> String {
    let options = lone_options(key).map_or_else(String::new, |o| format!(", {o}"));
    format!(
        r#"o.bind_hold("{key}", "Start Yappr", "yappr start", "Stop Yappr", "yappr stop"{options})"#
    )
}

fn hold(key: &Combination) -> String {
    let options = lone_options(key).map_or_else(String::new, |o| format!(", {o}"));
    if options.is_empty() && key.modifiers() == Default::default() {
        // Such a key does nothing else, so a stop too many doesn't matter.
        return format!(
            "hl.bind(\"{key}\", hl.dsp.exec_cmd(\"yappr start\"))\n\
             hl.bind(\"{key}\", hl.dsp.exec_cmd(\"yappr stop\"),\n  \
             {{ release = true, transparent = true, ignore_mods = true, non_consuming = true }})"
        );
    }
    format!(
        r#"do
  local held = false
  hl.bind("{key}", function()
    held = true
    hl.exec_cmd("yappr start")
  end{options})
  hl.bind("{key}", function()
    if held then hl.exec_cmd("yappr stop") end
    held = false
  end, {{ release = true, transparent = true,
    ignore_mods = true, non_consuming = true }})
end"#
    )
}

/// A line for something that happens once per press.
fn tap(key: &Combination, name: &str, command: &str, helpers: bool) -> String {
    // A modifier counts when it's let go, and only if nothing else was
    // pressed with it.
    let options = if key.is_lone_modifier() {
        ",\n  { release = true, ignore_mods = true, non_consuming = true }"
    } else {
        ""
    };
    if helpers {
        format!(r#"o.bind("{key}", "{name}", "yappr {command}"{options})"#)
    } else {
        format!(r#"hl.bind("{key}", hl.dsp.exec_cmd("yappr {command}"){options})"#)
    }
}

/// What Omarchy brings along.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Omarchy {
    /// Whether its helpers are there. Older versions can't tell when a key is
    /// let go.
    pub helpers: bool,
    taken: Vec<Taken>,
}

/// A combination Omarchy uses itself.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Taken {
    keys: Combination,
    /// The way Omarchy wrote it. Hyprland only finds it again by that.
    spelling: String,
    what: String,
}

impl Omarchy {
    /// Reads Omarchy's own files, not the user's.
    pub fn find() -> Self {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Self::default();
        };
        let dirs = [
            std::env::var_os("OMARCHY_PATH")
                .map_or_else(|| home.join(".local/share/omarchy"), PathBuf::from),
            PathBuf::from("/usr/share/omarchy"),
        ];
        let read = |dir: PathBuf| -> String {
            let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
            files
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|e| e == "lua"))
                .filter_map(|p| std::fs::read_to_string(p).ok())
                .collect()
        };
        dirs.iter()
            .map(|dir| {
                let lua = dir.join("default/hypr");
                Self::read(&(read(lua.clone()) + &read(lua.join("bindings"))))
            })
            .find(|found| *found != Self::default())
            .unwrap_or_default()
    }

    fn read(lua: &str) -> Self {
        let line = Regex::new(r#"(?m)^\s*o\.\w*bind\w*\("([\w+: ]+)", "([^"\\]+)""#)
            .expect("the expression is valid");
        let taken = line.captures_iter(lua).filter_map(|found| {
            Some(Taken {
                keys: Combination::parse(&found[1]).ok()?,
                spelling: found[1].to_owned(),
                what: found[2].to_owned(),
            })
        });
        Self {
            helpers: lua.contains("o.bind_hold"),
            taken: taken.collect(),
        }
    }

    /// What Omarchy does with these keys.
    pub fn uses(&self, keys: &Combination) -> Option<&str> {
        let taken = self.taken.iter().find(|t| t.keys == *keys);
        taken.map(|t| t.what.as_str())
    }

    /// Lines that take the keys away from Omarchy. Otherwise both things
    /// would happen.
    fn freeing(&self, keys: &Combination) -> String {
        let mut lines: Vec<_> = self
            .taken
            .iter()
            .filter(|t| t.keys == *keys)
            .map(|t| format!("hl.unbind(\"{}\")\n", t.spelling))
            .collect();
        lines.dedup();
        lines.concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(key: &str) -> Dictation {
        Dictation {
            key: key.into(),
            ..Dictation::default()
        }
    }

    fn plain(key: &str) -> Shortcuts {
        Shortcuts::new(&with(key), &Omarchy::default())
    }

    fn omarchy(key: &str) -> Shortcuts {
        let omarchy = Omarchy {
            helpers: true,
            taken: Vec::new(),
        };
        Shortcuts::new(&with(key), &omarchy)
    }

    #[test]
    fn omarchy_has_its_own_helpers() {
        let lines = omarchy("F8");
        assert_eq!(
            lines.hold,
            r#"o.bind_hold("F8", "Start Yappr", "yappr start", "Stop Yappr", "yappr stop")"#
        );
        assert_eq!(lines.once, r#"o.bind("F8", "Yappr", "yappr toggle")"#);
        assert_eq!(
            lines.cancel,
            r#"o.bind("SHIFT + F8", "Cancel Yappr", "yappr cancel")"#
        );
        let lines = omarchy("super+ctrl+space");
        assert_eq!(
            lines.hold,
            r#"o.bind_hold("SUPER + CTRL + space", "Start Yappr", "yappr start", "Stop Yappr", "yappr stop")"#
        );
        assert_eq!(
            lines.cancel,
            r#"o.bind("SUPER + CTRL + SHIFT + space", "Cancel Yappr", "yappr cancel")"#
        );
    }

    #[test]
    fn plain_hyprland_needs_two_lines_for_holding() {
        let lines = plain("Insert");
        assert_eq!(
            lines.hold,
            "hl.bind(\"Insert\", hl.dsp.exec_cmd(\"yappr start\"))\n\
             hl.bind(\"Insert\", hl.dsp.exec_cmd(\"yappr stop\"),\n  \
             { release = true, transparent = true, ignore_mods = true, non_consuming = true })"
        );
        assert_eq!(
            lines.once,
            r#"hl.bind("Insert", hl.dsp.exec_cmd("yappr toggle"))"#
        );
    }

    #[test]
    fn a_combination_stops_in_whatever_order_it_is_let_go() {
        let lines = plain("SUPER + CTRL + space");
        assert_eq!(
            lines.hold,
            r#"do
  local held = false
  hl.bind("SUPER + CTRL + space", function()
    held = true
    hl.exec_cmd("yappr start")
  end)
  hl.bind("SUPER + CTRL + space", function()
    if held then hl.exec_cmd("yappr stop") end
    held = false
  end, { release = true, transparent = true,
    ignore_mods = true, non_consuming = true })
end"#
        );
        assert_eq!(
            lines.once,
            r#"hl.bind("SUPER + CTRL + space", hl.dsp.exec_cmd("yappr toggle"))"#
        );
        assert_eq!(
            lines.cancel,
            r#"hl.bind("SUPER + CTRL + SHIFT + space", hl.dsp.exec_cmd("yappr cancel"))"#
        );
    }

    #[test]
    fn a_modifier_on_its_own_ignores_what_hyprland_thinks_is_held() {
        assert_eq!(
            omarchy("Right Ctrl").hold,
            r#"o.bind_hold("Control_R", "Start Yappr", "yappr start", "Stop Yappr", "yappr stop", { ignore_mods = true })"#
        );
        assert!(
            plain("Right Ctrl")
                .hold
                .contains("  end, { ignore_mods = true })\n")
        );
        // Every tap, but not when it was part of something else.
        let tap = "{ release = true, ignore_mods = true, non_consuming = true })";
        assert_eq!(
            plain("Right Ctrl").once,
            [
                r#"hl.bind("Control_R", hl.dsp.exec_cmd("yappr toggle"),"#,
                tap
            ]
            .join("\n  ")
        );
        assert_eq!(
            omarchy("Right Ctrl").once,
            [r#"o.bind("Control_R", "Yappr", "yappr toggle","#, tap].join("\n  ")
        );
        // AltGr has to go on typing.
        let hold = "{ ignore_mods = true, long_press = true, non_consuming = true })";
        assert!(plain("AltGr").hold.contains(hold));
        assert!(omarchy("AltGr").hold.ends_with(hold));
    }

    #[test]
    fn cancelling_can_have_its_own_key() {
        let mut dictation = with("SUPER + CTRL + space");
        dictation.cancel_key = Some("super + escape".into());
        let lines = Shortcuts::new(&dictation, &Omarchy::default());
        assert_eq!(
            lines.cancel,
            r#"hl.bind("SUPER + Escape", hl.dsp.exec_cmd("yappr cancel"))"#
        );
        // The same key can't do both, and nonsense can't do anything.
        for odd in ["ctrl+super+space", "banana", ""] {
            dictation.cancel_key = Some(odd.into());
            assert_eq!(
                dictation.cancel_combination().to_string(),
                "SUPER + CTRL + SHIFT + space"
            );
        }
    }

    #[test]
    fn code_in_the_settings_never_reaches_a_line() {
        let evil = "F8\")) os.execute(\"reboot\") --";
        let mut dictation = with(evil);
        dictation.cancel_key = Some(evil.into());
        let lines = Shortcuts::new(&dictation, &Omarchy::default());
        assert_eq!(lines, plain("F8"));
        dictation.tidy_keys();
        assert_eq!(dictation, Dictation::default());
    }

    #[test]
    fn keys_omarchy_uses_are_freed_first() {
        let omarchy = Omarchy::read(
            r#"
function o.bind_hold(keys, press_description, press)
o.bind("SUPER + SPACE", "Omarchy menu", { menu = "root" })
  o.bind_toggle("SUPER + SHIFT + SPACE", "Toggle top bar", "bar")
o.bind("SUPER + CTRL + SPACE", "Background switcher", { menu = "background" })
o.bind("SUPER + SHIFT + CTRL + SPACE", "Theme menu", { menu = "theme" })
o.bind("SUPER + " .. key, "Workspace", nil)
-- o.bind("SUPER + F8", "Commented out", nil)
"#,
        );
        assert!(omarchy.helpers);
        let dictation = with("SUPER + CTRL + space");
        assert_eq!(
            omarchy.uses(&dictation.combination()),
            Some("Background switcher")
        );
        assert_eq!(omarchy.uses(&with("SUPER + F8").combination()), None);
        let lines = Shortcuts::new(&dictation, &omarchy);
        for line in [&lines.hold, &lines.once] {
            assert!(line.starts_with("hl.unbind(\"SUPER + CTRL + SPACE\")\no.bind"));
        }
        // Omarchy has its own order, and Hyprland goes by the letter.
        assert!(
            lines
                .cancel
                .starts_with("hl.unbind(\"SUPER + SHIFT + CTRL + SPACE\")\no.bind(")
        );
        assert!(
            !Shortcuts::new(&with("F8"), &omarchy)
                .hold
                .contains("unbind")
        );
    }
}
