//! The lines that connect a key to Yappr. They are only ever shown: the
//! user's Hyprland settings are never changed.

use crate::settings::Press;
use std::path::PathBuf;

/// Single keys that rarely do anything else. F9 is Omarchy's own dictation
/// key.
pub const KEYS: [&str; 5] = ["F8", "F9", "F10", "Insert", "Pause"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcuts {
    pub hold: String,
    pub once: String,
    pub cancel: String,
}

impl Shortcuts {
    pub fn new(key: &str, omarchy: bool) -> Self {
        if omarchy {
            Self {
                hold: format!(
                    r#"o.bind_hold("{key}", "Start Yappr", "yappr start", "Stop Yappr", "yappr stop")"#
                ),
                once: format!(r#"o.bind("{key}", "Yappr", "yappr toggle")"#),
                cancel: format!(r#"o.bind("SHIFT + {key}", "Cancel Yappr", "yappr cancel")"#),
            }
        } else {
            let bind = |keys: &str, command: &str| {
                format!(r#"hl.bind("{keys}", hl.dsp.exec_cmd("yappr {command}"))"#)
            };
            Self {
                hold: format!(
                    "{}\n{}",
                    bind(key, "start"),
                    format_args!(
                        r#"hl.bind("{key}", hl.dsp.exec_cmd("yappr stop"), {{ release = true }})"#
                    ),
                ),
                once: bind(key, "toggle"),
                cancel: bind(&format!("SHIFT + {key}"), "cancel"),
            }
        }
    }

    pub fn for_press(&self, press: Press) -> &str {
        match press {
            Press::Hold => &self.hold,
            Press::Once => &self.once,
        }
    }
}

/// Whether Omarchy's helpers are there. Older versions can't tell when a key
/// is let go.
pub fn has_omarchy_helpers() -> bool {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return false;
    };
    let dirs = [
        std::env::var_os("OMARCHY_PATH")
            .map_or_else(|| home.join(".local/share/omarchy"), PathBuf::from),
        PathBuf::from("/usr/share/omarchy"),
    ];
    dirs.iter().any(|dir| {
        let files = std::fs::read_dir(dir.join("default/hypr"))
            .into_iter()
            .flatten()
            .flatten();
        files
            .filter(|f| f.path().extension().is_some_and(|e| e == "lua"))
            .any(|f| {
                std::fs::read_to_string(f.path()).is_ok_and(|text| text.contains("o.bind_hold"))
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omarchy_has_its_own_helpers() {
        let lines = Shortcuts::new("F8", true);
        assert_eq!(
            lines.hold,
            r#"o.bind_hold("F8", "Start Yappr", "yappr start", "Stop Yappr", "yappr stop")"#
        );
        assert_eq!(lines.once, r#"o.bind("F8", "Yappr", "yappr toggle")"#);
        assert_eq!(
            lines.cancel,
            r#"o.bind("SHIFT + F8", "Cancel Yappr", "yappr cancel")"#
        );
    }

    #[test]
    fn plain_hyprland_needs_two_lines_for_holding() {
        let lines = Shortcuts::new("Insert", false);
        assert_eq!(
            lines.hold,
            "hl.bind(\"Insert\", hl.dsp.exec_cmd(\"yappr start\"))\n\
             hl.bind(\"Insert\", hl.dsp.exec_cmd(\"yappr stop\"), { release = true })"
        );
        assert_eq!(
            lines.once,
            r#"hl.bind("Insert", hl.dsp.exec_cmd("yappr toggle"))"#
        );
    }
}
