//! Getting along with GNOME, where Yappr has to ask for what Hyprland simply
//! allows: `insert` puts text into other apps, `shortcut` hears the key and
//! `notify` says what the pill would have said.
//!
//! All of it talks over D-Bus and waits for answers. It never runs where
//! something is decided or drawn.

pub mod bus;
pub mod fields;
pub mod insert;
pub mod keyboard;
pub mod memory;
pub mod notify;
pub mod portal;
#[cfg(test)]
mod pretended;
pub mod shortcut;

use crate::insert::Environment;
use bus::Bus;
use memory::Memory;
use portal::Portal;

/// What the window shows about it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    pub shortcut: Shortcut,
    /// Whether other apps show their text fields. `None` until that's known.
    pub fields: Option<bool>,
    pub typing: Typing,
}

/// The key that GNOME watches for Yappr.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Shortcut {
    #[default]
    Looking,
    /// This GNOME can't do it. The user can add a shortcut by hand.
    Missing,
    /// Nobody has asked for it yet.
    Off,
    /// GNOME is showing its question.
    Asking,
    /// The user said no, or GNOME did.
    Refused,
    On {
        /// The key in Yappr's spelling, if GNOME said it in a way that can be
        /// understood. It may be another one than Yappr suggested.
        key: Option<String>,
        /// Whether GNOME shows a window for changing it.
        /// The same for the one that cancels.
        cancel: Option<String>,
        can_change: bool,
    },
}

/// Whether Yappr may press keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Typing {
    #[default]
    Looking,
    Missing,
    NotAsked,
    Asking,
    Refused,
    Allowed,
}

/// What the threads for GNOME report to the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Shortcut(Shortcut),
    Key(shortcut::Pressed),
    Looked {
        fields: Option<bool>,
        typing: Typing,
    },
}

/// Turning this on makes apps show their text fields. It's only ever shown:
/// Yappr doesn't change GNOME's settings.
pub const SHOW_FIELDS: &str =
    "gsettings set org.gnome.desktop.interface toolkit-accessibility true";

/// Looks at everything the user can change outside of Yappr. Takes a moment.
pub fn look(environment: &Environment, memory: &Memory) -> News {
    async_io::block_on(async {
        let Ok(bus) = Bus::session(environment, bus::ANSWER).await else {
            return News::Looked {
                fields: None,
                typing: Typing::Missing,
            };
        };
        let fields = fields::are_shown(&bus).await.ok();
        let version = Portal::new(bus).version(keyboard::INTERFACE).await;
        let kept = memory.get();
        let typing = match version {
            Err(_) | Ok(None) => Typing::Missing,
            _ if kept.keyboard.is_some() => Typing::Allowed,
            _ if kept.no_keyboard => Typing::Refused,
            _ => Typing::NotAsked,
        };
        News::Looked { fields, typing }
    })
}

/// Asks for the keyboard now, so that it isn't asked in the middle of a
/// dictation. Returns when the user has decided.
pub fn ask_for_keyboard(environment: &Environment, memory: &Memory) -> News {
    async_io::block_on(async {
        match keyboard::Keyboard::open(environment, memory).await {
            Ok(keyboard) => keyboard.close().await,
            Err(e) => log::info!("GNOME doesn't let Yappr press keys: {e}"),
        }
    });
    look(environment, memory)
}
