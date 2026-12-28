//! Getting the text into the focused app.
//!
//! The text always travels through stdin. Command arguments can be read by
//! every other process.

use crate::{
    desktop,
    gnome::{insert::Gnome, memory::Memory},
    settings::Insert,
    subprocess::{self, Output},
};
use serde_json::Value;
use std::{process::Command, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The text is in the focused app.
    Inserted,
    /// That didn't work, and the text is on the clipboard.
    Copied,
    /// Neither worked. The text is still in the history.
    Failed,
}

pub trait Inserter: Send {
    fn insert(&mut self, text: &str, how: Insert) -> Outcome;
    /// Which desktop to talk to from now on.
    fn set_environment(&mut self, _: Environment) {}
}

/// The variables that say which desktop to talk to. They change when a
/// graphical session appears after this process started.
pub type Environment = Vec<(String, String)>;

/// `wtype` and `wl-clipboard`.
#[derive(Default)]
pub struct Desktop {
    environment: Environment,
    /// GNOME offers neither of the two for typing.
    gnome: Gnome,
}

const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(5);
/// The compositor needs a moment to offer the new clipboard to the app.
const BEFORE_PASTE: Duration = Duration::from_millis(100);
/// And the app needs a moment to read it before the old one comes back.
const BEFORE_RESTORE: Duration = Duration::from_millis(400);
/// Larger clipboards aren't carried around for a dictation.
const LARGEST_CLIPBOARD: usize = 16 * 1024 * 1024;

impl Desktop {
    pub fn new(environment: Environment) -> Self {
        Self {
            environment,
            gnome: Gnome::default(),
        }
    }

    /// Remembers what GNOME has been asked.
    pub fn remembering(mut self, memory: Memory) -> Self {
        self.gnome = Gnome::new(memory);
        self
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command.envs(self.environment.iter().cloned());
        // wtype reads its input in the locale's encoding, and a service may
        // have been started without one.
        command.env("LC_ALL", "C.UTF-8");
        command
    }

    fn run(
        &self,
        program: &str,
        arguments: &[&str],
        stdin: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Output, String> {
        let mut command = self.command(program);
        command.args(arguments);
        match subprocess::run(command, stdin, timeout) {
            Ok(output) if output.status.success() => Ok(output),
            Ok(output) => Err(format!("{program} failed: {}", output.complaint())),
            Err(e) => Err(format!("{program} can't run: {e}")),
        }
    }

    fn type_text(&self, text: &str) -> Result<(), String> {
        let timeout =
            Duration::from_secs(10) + Duration::from_millis(10) * text.chars().count() as u32;
        self.run("wtype", &["-"], Some(text.as_bytes()), timeout)
            .map(drop)
    }

    fn press_paste(&self) -> Result<(), String> {
        // Terminals use Ctrl+V for something else.
        let arguments: &[&str] = if self.terminal_is_focused() {
            &[
                "-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl",
            ]
        } else {
            &["-M", "ctrl", "-k", "v", "-m", "ctrl"]
        };
        self.run("wtype", arguments, None, Duration::from_secs(5))
            .map(drop)
    }

    fn terminal_is_focused(&self) -> bool {
        let ask = |program: &str, arguments: &[&str]| {
            let out = self.run(program, arguments, None, Duration::from_secs(1));
            serde_json::from_slice::<Value>(&out.ok()?.stdout).ok()
        };
        let class = ask("hyprctl", &["-j", "activewindow"])
            .and_then(|window| Some(window.get("class")?.as_str()?.to_owned()))
            .or_else(|| focused_in_sway(&ask("swaymsg", &["-r", "-t", "get_tree"])?));
        class.is_some_and(|c| is_terminal(&c))
    }
}

/// The class of the focused window somewhere in Sway's tree.
fn focused_in_sway(node: &Value) -> Option<String> {
    if node["focused"] == true {
        let class = node["app_id"].as_str();
        let class = class.or(node["window_properties"]["class"].as_str());
        return class.map(str::to_owned);
    }
    ["nodes", "floating_nodes"]
        .iter()
        .filter_map(|n| node[n].as_array())
        .flatten()
        .find_map(focused_in_sway)
}

const TERMINALS: [&str; 16] = [
    "alacritty",
    "kitty",
    "foot",
    "footclient",
    "wezterm",
    "org.wezfurlong.wezterm",
    "ghostty",
    "com.mitchellh.ghostty",
    "konsole",
    "org.kde.konsole",
    "org.gnome.terminal",
    "org.gnome.ptyxis",
    "xterm",
    "urxvt",
    "terminator",
    "tilix",
];

pub(crate) fn is_terminal(class: &str) -> bool {
    let class = class.to_lowercase();
    // Omarchy opens its terminal tools with classes such as "org.omarchy.btop".
    TERMINALS.contains(&class.as_str()) || class.starts_with("org.omarchy.")
}

/// What pasting needs from the clipboard. A trait because the order of the
/// steps is what matters, and that can be tested without a desktop.
trait Clipboard {
    fn save(&self) -> Option<Saved>;
    fn copy(&self, text: &str) -> Result<(), String>;
    fn paste(&self) -> Result<(), String>;
    fn restore(&self, saved: &Saved) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Saved {
    mime: String,
    bytes: Vec<u8>,
}

impl Clipboard for Desktop {
    fn save(&self) -> Option<Saved> {
        let list = self
            .run("wl-paste", &["--list-types"], None, CLIPBOARD_TIMEOUT)
            .ok()?;
        let mime = preferred_type(&String::from_utf8_lossy(&list.stdout))?;
        let bytes = self
            .run(
                "wl-paste",
                &["--no-newline", "--type", &mime],
                None,
                CLIPBOARD_TIMEOUT,
            )
            .ok()?
            .stdout;
        (!bytes.is_empty() && bytes.len() <= LARGEST_CLIPBOARD).then_some(Saved { mime, bytes })
    }

    fn copy(&self, text: &str) -> Result<(), String> {
        let arguments = ["--type", "text/plain;charset=utf-8"];
        self.run(
            "wl-copy",
            &arguments,
            Some(text.as_bytes()),
            CLIPBOARD_TIMEOUT,
        )
        .map(drop)
    }

    fn paste(&self) -> Result<(), String> {
        self.press_paste()
    }

    fn restore(&self, saved: &Saved) -> Result<(), String> {
        self.run(
            "wl-copy",
            &["--type", &saved.mime],
            Some(&saved.bytes),
            CLIPBOARD_TIMEOUT,
        )
        .map(drop)
    }
}

/// The type a normal paste would have used: text first, then whatever the
/// app listed first.
fn preferred_type(list: &str) -> Option<String> {
    let types: Vec<&str> = list
        .lines()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"]
        .iter()
        .find_map(|want| types.iter().find(|t| t.eq_ignore_ascii_case(want)))
        .or(types.first())
        .map(|t| (*t).to_owned())
}

fn paste(
    clipboard: &dyn Clipboard,
    text: &str,
    before_paste: Duration,
    before_restore: Duration,
) -> Outcome {
    let saved = clipboard.save();
    if let Err(e) = clipboard.copy(text) {
        log::warn!("{e}");
        return Outcome::Failed;
    }
    std::thread::sleep(before_paste);
    if let Err(e) = clipboard.paste() {
        log::warn!("{e}");
        // The text stays on the clipboard: that's where it is found now.
        return Outcome::Copied;
    }
    if let Some(saved) = saved {
        std::thread::sleep(before_restore);
        if let Err(e) = clipboard.restore(&saved) {
            log::warn!("the previous clipboard couldn't be restored: {e}");
        }
    }
    Outcome::Inserted
}

impl Inserter for Desktop {
    fn set_environment(&mut self, environment: Environment) {
        self.environment = environment;
    }

    fn insert(&mut self, text: &str, how: Insert) -> Outcome {
        if desktop::is_gnome(&self.environment) {
            let mut gnome = std::mem::take(&mut self.gnome);
            let outcome = gnome.insert(&self.environment, text, how, &|text| self.copy(text));
            self.gnome = gnome;
            return outcome;
        }
        if how == Insert::Paste {
            return paste(self, text, BEFORE_PASTE, BEFORE_RESTORE);
        }
        let Err(e) = self.type_text(text) else {
            return Outcome::Inserted;
        };
        log::warn!("{e}");
        match self.copy(text) {
            Ok(()) => Outcome::Copied,
            Err(e) => {
                log::warn!("{e}");
                Outcome::Failed
            }
        }
    }
}

/// Copies text the user asked to have on the clipboard.
pub fn copy(environment: Environment, text: &str) -> Result<(), String> {
    Desktop::new(environment).copy(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        saved: Option<Saved>,
        broken: &'static str,
        log: RefCell<Vec<&'static str>>,
    }

    impl Fake {
        fn step(&self, name: &'static str) -> Result<(), String> {
            self.log.borrow_mut().push(name);
            if self.broken == name {
                Err("broken".into())
            } else {
                Ok(())
            }
        }
    }

    impl Clipboard for Fake {
        fn save(&self) -> Option<Saved> {
            self.step("save").ok()?;
            self.saved.clone()
        }
        fn copy(&self, _: &str) -> Result<(), String> {
            self.step("copy")
        }
        fn paste(&self) -> Result<(), String> {
            self.step("paste")
        }
        fn restore(&self, _: &Saved) -> Result<(), String> {
            self.step("restore")
        }
    }

    fn try_paste(broken: &'static str, full: bool) -> (Outcome, Vec<&'static str>) {
        let fake = Fake {
            saved: full.then(|| Saved {
                mime: "text/plain".into(),
                bytes: b"old".to_vec(),
            }),
            broken,
            log: RefCell::default(),
        };
        let outcome = paste(&fake, "new", Duration::ZERO, Duration::ZERO);
        (outcome, fake.log.into_inner())
    }

    #[test]
    fn the_clipboard_is_saved_first_and_restored_last() {
        let steps = vec!["save", "copy", "paste", "restore"];
        assert_eq!(try_paste("", true), (Outcome::Inserted, steps.clone()));
        assert_eq!(try_paste("restore", true), (Outcome::Inserted, steps));
    }

    #[test]
    fn an_empty_clipboard_is_not_restored() {
        assert_eq!(
            try_paste("", false),
            (Outcome::Inserted, vec!["save", "copy", "paste"])
        );
    }

    #[test]
    fn after_a_failed_paste_the_text_stays_on_the_clipboard() {
        assert_eq!(
            try_paste("paste", true),
            (Outcome::Copied, vec!["save", "copy", "paste"])
        );
        assert_eq!(try_paste("copy", true).0, Outcome::Failed);
    }

    #[test]
    fn text_is_preferred_over_other_types() {
        assert_eq!(
            preferred_type("text/html\ntext/plain\nTEXT\n").as_deref(),
            Some("text/plain")
        );
        assert_eq!(
            preferred_type("image/png\nimage/bmp\n").as_deref(),
            Some("image/png")
        );
        assert_eq!(preferred_type("\n"), None);
    }

    #[test]
    fn sway_knows_the_focused_window() {
        let tree = serde_json::json!({ "focused": false, "nodes": [
            { "focused": false, "app_id": "firefox", "nodes": [] },
            { "focused": false, "nodes": [], "floating_nodes": [
                { "focused": true, "app_id": null, "window_properties": { "class": "XTerm" } },
            ]},
        ]});
        assert_eq!(focused_in_sway(&tree).as_deref(), Some("XTerm"));
        assert_eq!(focused_in_sway(&serde_json::json!({})), None);
    }

    #[test]
    fn terminals_are_recognised() {
        assert!(is_terminal("Alacritty") && is_terminal("com.mitchellh.ghostty"));
        assert!(is_terminal("org.omarchy.btop"));
        assert!(!is_terminal("chromium") && !is_terminal("footnote"));
    }
}
