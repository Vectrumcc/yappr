//! A key with any modifiers, such as Super + Ctrl + Space.
//!
//! It ends up in lines of Lua that people paste into their settings, so only
//! names from the lists in here ever get into one. They are xkbcommon's names,
//! which is what Hyprland looks keys up by.
//!
//! Hyprland compares with what a key gives without Shift, AltGr or Num Lock.
//! That's why there is no `exclam` or `KP_1` in the lists: such a line would
//! be accepted and never do anything.

use crate::settings::Press;
use std::fmt;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub logo: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Modifiers {
    /// In the order they are always written.
    fn each(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        [
            (self.logo, "SUPER", "Super"),
            (self.ctrl, "CTRL", "Ctrl"),
            (self.alt, "ALT", "Alt"),
            (self.shift, "SHIFT", "Shift"),
        ]
        .into_iter()
        .filter(|(on, ..)| *on)
        .map(|(_, name, friendly)| (name, friendly))
    }

    /// "Super + Ctrl", for showing what is held so far.
    pub fn friendly(self) -> String {
        let names: Vec<_> = self.each().map(|(_, friendly)| friendly).collect();
        names.join(" + ")
    }

    fn any(self) -> bool {
        self != Self::default()
    }

    /// Whether the key does something else than typing.
    fn frees_the_key(self) -> bool {
        self.logo || self.ctrl || self.alt
    }
}

/// Written with `to_string` it's Hyprland's spelling, which is also what the
/// settings keep.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Combination {
    modifiers: Modifiers,
    /// One of the names below.
    key: String,
}

/// Why something isn't a combination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Odd {
    Nothing,
    OnlyModifiers,
    TwoKeys,
    /// Something like Super + Right Ctrl.
    NotAlone(String),
    Unknown(String),
    /// Shift turned the key into this, and only the keyboard knows from what.
    Shifted(String),
    /// Waits for the next key to put an accent on it.
    Accent,
}

impl Odd {
    pub fn explain(&self) -> String {
        match self {
            Self::Nothing => "Type something like Super + Ctrl + Space".into(),
            Self::OnlyModifiers => {
                "One more key is missing. To use a modifier on its own, type which one, such as Right Ctrl".into()
            }
            Self::TwoKeys => "Only one key can go with Super, Ctrl, Alt and Shift".into(),
            Self::NotAlone(key) => format!("{key} only works on its own"),
            Self::Unknown(word) if word.is_empty() => "Yappr doesn’t know that key".into(),
            Self::Unknown(word) => format!("Yappr doesn’t know a key called {word}"),
            Self::Shifted(became) => format!(
                "Shift turns that key into {became}. Type the one below it, such as Shift + 1"
            ),
            Self::Accent => {
                "Yappr can’t tell which accent that is. Type its name, such as dead_circumflex".into()
            }
        }
    }
}

/// Hyprland's name, ours, and other ways to write it.
type Named = (&'static str, &'static str, &'static str);

const NAMED: &[Named] = &[
    ("space", "Space", "spacebar leertaste"),
    ("Return", "Enter", ""),
    ("Tab", "Tab", ""),
    ("Escape", "Escape", "esc"),
    ("BackSpace", "Backspace", ""),
    ("Delete", "Delete", "del entf"),
    ("Insert", "Insert", "ins einfg"),
    ("Home", "Home", "pos1"),
    ("End", "End", "ende"),
    ("Page_Up", "Page Up", "prior pgup bildauf"),
    ("Page_Down", "Page Down", "next pgdn pgdown bildab"),
    ("Left", "Left", "leftarrow arrowleft"),
    ("Right", "Right", "rightarrow arrowright"),
    ("Up", "Up", "uparrow arrowup"),
    ("Down", "Down", "downarrow arrowdown"),
    // The second names are what Alt and Ctrl make of these two.
    ("Print", "Print", "printscreen prtsc prtscr druck sysreq"),
    ("Pause", "Pause", "break"),
    ("Scroll_Lock", "Scroll Lock", "rollen"),
    ("Menu", "Menu", "contextmenu"),
    // Hyprland doesn't look at Num Lock, so these are the names without it.
    ("KP_Insert", "Num 0", "kp0 numpad0"),
    ("KP_End", "Num 1", "kp1 numpad1"),
    ("KP_Down", "Num 2", "kp2 numpad2"),
    ("KP_Next", "Num 3", "kp3 numpad3 kppagedown"),
    ("KP_Left", "Num 4", "kp4 numpad4"),
    ("KP_Begin", "Num 5", "kp5 numpad5 begin"),
    ("KP_Right", "Num 6", "kp6 numpad6"),
    ("KP_Home", "Num 7", "kp7 numpad7"),
    ("KP_Up", "Num 8", "kp8 numpad8"),
    ("KP_Prior", "Num 9", "kp9 numpad9 kppageup"),
    (
        "KP_Delete",
        "Num Comma",
        "kpdecimal kpseparator decimal separator numdot numperiod",
    ),
    ("KP_Add", "Num Plus", "add"),
    ("KP_Subtract", "Num Minus", "subtract"),
    ("KP_Multiply", "Num Times", "multiply"),
    ("KP_Divide", "Num Divide", "divide"),
    ("KP_Enter", "Num Enter", ""),
    ("dead_grave", "Accent `", ""),
    ("dead_acute", "Accent ´", ""),
    ("dead_circumflex", "Accent ^", ""),
    ("dead_tilde", "Accent ~", ""),
    ("dead_diaeresis", "Accent ¨", ""),
    ("dead_abovering", "Accent °", ""),
    ("dead_caron", "Accent ˇ", ""),
    ("dead_cedilla", "Accent ¸", ""),
    ("dead_ogonek", "Accent ˛", ""),
    ("dead_macron", "Accent ¯", ""),
    ("dead_breve", "Accent ˘", ""),
    ("dead_abovedot", "Accent ˙", ""),
    ("dead_doubleacute", "Accent ˝", ""),
];

/// Modifiers that can be the key themselves.
const LONE: &[Named] = &[
    ("Control_R", "Right Ctrl", "ctrlr rctrl rightcontrol"),
    ("Control_L", "Left Ctrl", "ctrll lctrl leftcontrol"),
    ("Alt_R", "Right Alt", "ralt"),
    ("Alt_L", "Left Alt", "lalt"),
    ("Super_R", "Right Super", "rsuper rightwin rightmeta"),
    ("Super_L", "Left Super", "lsuper leftwin leftmeta"),
    ("Shift_R", "Right Shift", "rshift"),
    ("Shift_L", "Left Shift", "lshift"),
    ("ISO_Level3_Shift", "AltGr", ""),
    ("Caps_Lock", "Caps Lock", "caps"),
];

/// Media and other special keys. Their names start with `XF86`.
const SPECIAL: &[Named] = &[
    ("AudioPlay", "Play", ""),
    ("AudioPause", "Media Pause", ""),
    ("AudioStop", "Stop", ""),
    ("AudioNext", "Next Track", ""),
    ("AudioPrev", "Previous Track", ""),
    ("AudioRewind", "Rewind", ""),
    ("AudioForward", "Fast Forward", ""),
    ("AudioRecord", "Record", ""),
    ("AudioMute", "Mute", ""),
    ("AudioMicMute", "Mic Mute", ""),
    ("AudioRaiseVolume", "Volume Up", ""),
    ("AudioLowerVolume", "Volume Down", ""),
    ("AudioMedia", "Media", ""),
    ("MonBrightnessUp", "Brightness Up", ""),
    ("MonBrightnessDown", "Brightness Down", ""),
    ("KbdBrightnessUp", "Keyboard Light Up", ""),
    ("KbdBrightnessDown", "Keyboard Light Down", ""),
    ("KbdLightOnOff", "Keyboard Light", ""),
    ("HomePage", "Home Page", ""),
    ("Mail", "Mail", ""),
    ("Search", "Search", ""),
    ("Calculator", "Calculator", ""),
    ("Explorer", "Explorer", ""),
    ("WWW", "Web", ""),
    ("Tools", "Tools", ""),
    ("Favorites", "Favorites", ""),
    ("Back", "Back", ""),
    ("Forward", "Forward", ""),
    ("Refresh", "Refresh", ""),
    ("Reload", "Reload", ""),
    ("Copy", "Copy", ""),
    ("Cut", "Cut", ""),
    ("Paste", "Paste", ""),
    ("New", "New", ""),
    ("Open", "Open", ""),
    ("Save", "Save", ""),
    ("Close", "Close", ""),
    ("Display", "Display", ""),
    ("Eject", "Eject", ""),
    ("TouchpadToggle", "Touchpad", ""),
    ("TouchpadOn", "Touchpad On", ""),
    ("TouchpadOff", "Touchpad Off", ""),
    ("WLAN", "Wi-Fi", ""),
    ("Bluetooth", "Bluetooth", ""),
    ("RFKill", "Flight Mode", ""),
    ("WebCam", "Webcam", ""),
    ("Phone", "Phone", ""),
    ("Messenger", "Messenger", ""),
    ("Documents", "Documents", ""),
    ("MyComputer", "My Computer", ""),
    ("Music", "Music", ""),
    ("Game", "Game", ""),
    ("Launch0", "Launch 0", ""),
    ("Launch1", "Launch 1", ""),
    ("Launch2", "Launch 2", ""),
    ("Launch3", "Launch 3", ""),
    ("Launch4", "Launch 4", ""),
    ("Launch5", "Launch 5", ""),
    ("Launch6", "Launch 6", ""),
    ("Launch7", "Launch 7", ""),
    ("Launch8", "Launch 8", ""),
    ("Launch9", "Launch 9", ""),
    ("LaunchA", "Launch A", ""),
    ("LaunchB", "Launch B", ""),
    ("LaunchC", "Launch C", ""),
    ("LaunchD", "Launch D", ""),
    ("LaunchE", "Launch E", ""),
    ("LaunchF", "Launch F", ""),
];

/// What keys around the world have on them without Shift.
const SIGNS: &[(char, &str)] = &[
    ('-', "minus"),
    ('=', "equal"),
    ('+', "plus"),
    (',', "comma"),
    ('.', "period"),
    ('/', "slash"),
    ('\\', "backslash"),
    (';', "semicolon"),
    (':', "colon"),
    ('\'', "apostrophe"),
    ('"', "quotedbl"),
    ('`', "grave"),
    ('[', "bracketleft"),
    (']', "bracketright"),
    ('{', "braceleft"),
    ('}', "braceright"),
    ('(', "parenleft"),
    (')', "parenright"),
    ('<', "less"),
    ('>', "greater"),
    ('#', "numbersign"),
    ('$', "dollar"),
    ('&', "ampersand"),
    ('*', "asterisk"),
    ('!', "exclam"),
    ('^', "asciicircum"),
    ('_', "underscore"),
    ('@', "at"),
    ('|', "bar"),
    ('~', "asciitilde"),
    ('´', "acute"),
    ('§', "section"),
    ('°', "degree"),
    ('²', "twosuperior"),
    ('½', "onehalf"),
    ('¡', "exclamdown"),
    ('¿', "questiondown"),
    ('«', "guillemotleft"),
    ('»', "guillemotright"),
    ('º', "masculine"),
    ('ª', "ordfeminine"),
];

const LETTERS: &[(char, &str)] = &[
    ('ä', "adiaeresis"),
    ('ö', "odiaeresis"),
    ('ü', "udiaeresis"),
    ('ß', "ssharp"),
    ('å', "aring"),
    ('æ', "ae"),
    ('ø', "oslash"),
    ('ð', "eth"),
    ('þ', "thorn"),
    ('ñ', "ntilde"),
    ('ç', "ccedilla"),
    ('à', "agrave"),
    ('á', "aacute"),
    ('â', "acircumflex"),
    ('ã', "atilde"),
    ('è', "egrave"),
    ('é', "eacute"),
    ('ê', "ecircumflex"),
    ('ë', "ediaeresis"),
    ('ì', "igrave"),
    ('í', "iacute"),
    ('î', "icircumflex"),
    ('ò', "ograve"),
    ('ó', "oacute"),
    ('ô', "ocircumflex"),
    ('õ', "otilde"),
    ('ù', "ugrave"),
    ('ú', "uacute"),
    ('û', "ucircumflex"),
    ('ý', "yacute"),
    ('ă', "abreve"),
    ('ą', "aogonek"),
    ('ā', "amacron"),
    ('č', "ccaron"),
    ('ć', "cacute"),
    ('ď', "dcaron"),
    ('đ', "dstroke"),
    ('ě', "ecaron"),
    ('ę', "eogonek"),
    ('ė', "eabovedot"),
    ('ē', "emacron"),
    ('ğ', "gbreve"),
    ('ģ', "gcedilla"),
    ('ı', "idotless"),
    ('į', "iogonek"),
    ('ī', "imacron"),
    ('ķ', "kcedilla"),
    ('ľ', "lcaron"),
    ('ļ', "lcedilla"),
    ('ł', "lstroke"),
    ('ň', "ncaron"),
    ('ń', "nacute"),
    ('ņ', "ncedilla"),
    ('ő', "odoubleacute"),
    ('ř', "rcaron"),
    ('š', "scaron"),
    ('ś', "sacute"),
    ('ş', "scedilla"),
    ('ť', "tcaron"),
    ('ů', "uring"),
    ('ű', "udoubleacute"),
    ('ų', "uogonek"),
    ('ū', "umacron"),
    ('ž', "zcaron"),
    ('ź', "zacute"),
    ('ż', "zabovedot"),
];

/// Nobody has to get spaces, hyphens and capitals right.
fn plain(word: &str) -> String {
    word.chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
}

fn named(list: &'static [Named], plain_word: &str) -> Option<&'static Named> {
    list.iter().find(|(name, friendly, others)| {
        plain(name) == plain_word
            || plain(friendly) == plain_word
            || others.split(' ').any(|o| o == plain_word)
    })
}

fn sign(c: char) -> Option<&'static str> {
    let c = c.to_lowercase().next().unwrap_or(c);
    let mut all = SIGNS.iter().chain(LETTERS);
    all.find(|(s, _)| *s == c).map(|(_, name)| *name)
}

/// The name of a key, however it was written.
fn key_name(word: &str) -> Option<String> {
    let mut chars = word.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_lowercase().to_string());
        }
        return sign(c).map(str::to_owned);
    }
    // For keys without a name, and for side buttons of a mouse. Numbers only,
    // so nothing else can hide in there.
    for (prefix, numbers) in [("code:", 9..=767), ("mouse:", 272..=287)] {
        let number = word
            .get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(prefix))
            .and_then(|_| word[prefix.len()..].parse::<u32>().ok());
        if let Some(number) = number.filter(|n| numbers.contains(n)) {
            return Some(format!("{prefix}{number}"));
        }
    }
    let word = plain(word);
    if word.is_empty() {
        return None;
    }
    if let Some(number) = word.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&number).then(|| format!("F{number}"));
    }
    if let Some((name, ..)) = named(NAMED, &word).or_else(|| named(LONE, &word)) {
        return Some((*name).to_owned());
    }
    let special = word.strip_prefix("xf86").unwrap_or(&word);
    if let Some((name, ..)) = named(SPECIAL, special) {
        return Some(format!("XF86{name}"));
    }
    SIGNS
        .iter()
        .chain(LETTERS)
        .find(|(_, name)| *name == word)
        .map(|(_, name)| (*name).to_owned())
}

/// What GPUI says about a key that was pressed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pressed<'a> {
    /// What is really held. GPUI leaves Shift out for signs.
    pub modifiers: Modifiers,
    pub key: &'a str,
    /// What the key types.
    pub types: Option<&'a str>,
}

impl Combination {
    /// Reads "super+ctrl+space", "Ctrl + Alt + D" and the like.
    pub fn parse(text: &str) -> Result<Self, Odd> {
        let text = text.trim();
        if text.is_empty() {
            return Err(Odd::Nothing);
        }
        // "Ctrl + +" means the key with the plus.
        let (text, plus) = match text.strip_suffix('+').map(str::trim_end) {
            Some("") => ("", true),
            Some(rest) => match rest.strip_suffix('+') {
                Some(rest) => (rest, true),
                None => (rest, false),
            },
            None => (text, false),
        };
        let mut found = Found::default();
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            // First as a whole, for "Page Up" and "Right Ctrl".
            if found.add(part)? {
                continue;
            }
            for word in part.split_whitespace() {
                if found.add(word)? {
                    continue;
                }
                for word_part in word.split('-').filter(|p| !p.is_empty()) {
                    if !found.add(word_part)? {
                        return Err(unknown(word));
                    }
                }
            }
        }
        if plus {
            found.add("+")?;
        }
        found.finish()
    }

    /// Translates a key pressed in the window.
    pub fn from_press(pressed: Pressed) -> Result<Self, Odd> {
        let Pressed {
            modifiers,
            key,
            types,
        } = pressed;
        if matches!(key, "shift" | "control" | "alt" | "platform" | "function") {
            return Err(Odd::OnlyModifiers);
        }
        let only = |text: &str| {
            let mut chars = text.chars();
            chars.next().filter(|_| chars.next().is_none())
        };
        // For letters such as ü, `key` is the one an American keyboard has in
        // that place. Cyrillic and others keep that one, because the first
        // layout is usually a Latin one, and that's where Hyprland looks.
        let typed = types.and_then(only).filter(|c| !c.is_ascii());
        let foreign = typed.filter(|c| sign(*c).is_some());
        let shown = foreign.or_else(|| only(key));
        if let Some(c) = shown.filter(|c| modifiers.shift && !c.is_alphabetic()) {
            return Err(Odd::Shifted(c.to_string()));
        }
        // Ctrl keeps every key from typing, so there it means nothing.
        let silent = types.is_none() && !modifiers.ctrl;
        if silent && only(key).is_some_and(|c| c.is_ascii_punctuation()) {
            return Err(Odd::Accent);
        }
        let name = match foreign {
            Some(c) => sign(c).map(str::to_owned),
            None => key_name(key),
        };
        let found = Found {
            modifiers,
            key: Some(name.ok_or_else(|| unknown(key))?),
        };
        found.finish()
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// Whether it's a modifier on its own, such as Right Ctrl.
    pub fn is_lone_modifier(&self) -> bool {
        LONE.iter().any(|(name, ..)| *name == self.key)
    }

    /// "Super + Ctrl + Space", for the window.
    pub fn friendly(&self) -> String {
        let names = self.modifiers.each().map(|(_, friendly)| friendly.into());
        let all: Vec<String> = names.chain([self.friendly_key()]).collect();
        all.join(" + ")
    }

    fn friendly_key(&self) -> String {
        let key = self.key.as_str();
        if key.len() == 1 {
            return key.to_uppercase();
        }
        if let Some((_, friendly, _)) = NAMED.iter().chain(LONE).find(|(n, ..)| *n == key) {
            return (*friendly).to_owned();
        }
        if let Some(name) = key.strip_prefix("XF86") {
            let found = SPECIAL.iter().find(|(n, ..)| *n == name);
            return found.map_or(name, |(_, friendly, _)| friendly).to_owned();
        }
        if let Some(number) = key.strip_prefix("code:") {
            return format!("Key {number}");
        }
        if let Some(number) = key.strip_prefix("mouse:") {
            return format!("Mouse {number}");
        }
        // Between plus signs, small marks are hard to see.
        match key {
            "minus" => return "Minus".into(),
            "plus" => return "Plus".into(),
            "comma" => return "Comma".into(),
            "period" => return "Period".into(),
            _ => {}
        }
        if let Some((c, _)) = LETTERS.iter().find(|(_, n)| *n == key) {
            // These two have no capital of their own.
            return match c {
                'ß' | 'ı' => c.to_string(),
                c => c.to_uppercase().collect(),
            };
        }
        let sign = SIGNS.iter().find(|(_, n)| *n == key);
        sign.map_or_else(|| key.to_owned(), |(c, _)| c.to_string())
    }

    /// Whether apps use this key for writing or moving around.
    fn is_for_writing(&self) -> bool {
        let key = self.key.as_str();
        let moves = matches!(
            key,
            "space" | "Return" | "Tab" | "Escape" | "BackSpace" | "Delete" | "Home" | "End"
        ) || matches!(
            key,
            "Page_Up" | "Page_Down" | "Left" | "Right" | "Up" | "Down"
        );
        moves
            || key.len() == 1
            || key.starts_with("KP_")
            || key.starts_with("dead_")
            || matches!(key, "mouse:272" | "mouse:273")
            || SIGNS.iter().chain(LETTERS).any(|(_, n)| *n == key)
    }

    /// Something to know before choosing it. Nothing in here forbids it.
    pub fn warning(&self, press: Press) -> Option<String> {
        let (name, m) = (self.friendly(), self.modifiers);
        if self.is_lone_modifier() {
            return Some(match (self.key.as_str(), press) {
                ("Caps_Lock", _) => format!("{name} still switches to capitals each time."),
                (_, Press::Once) => {
                    format!("A short tap on {name} counts. With another key it works as before.")
                }
                ("ISO_Level3_Shift", Press::Hold) => {
                    "Yappr starts once you’ve held AltGr for a moment, so you can still type with it."
                        .into()
                }
                ("Alt_R", Press::Hold) => {
                    "Yappr also starts when you use it with another key. If yours says AltGr, type that instead."
                        .into()
                }
                _ => format!("Yappr also starts when you use {name} with another key."),
            });
        }
        if !m.frees_the_key() && self.is_for_writing() {
            return Some(format!(
                "{name} won’t work in other apps any more. Add Super or Ctrl to keep it."
            ));
        }
        let only = |logo, ctrl, alt| (m.logo, m.ctrl, m.alt) == (logo, ctrl, alt);
        if only(false, true, true) && self.key.starts_with('F') {
            return Some(format!(
                "{name} leaves the desktop on most computers, so Yappr never hears it."
            ));
        }
        let used = if only(false, true, false) {
            match (self.key.as_str(), m.shift) {
                ("c", _) => Some("copy"),
                ("v", _) => Some("paste"),
                ("x", false) => Some("cut"),
                ("z", _) => Some("undo"),
                ("a", false) => Some("select everything"),
                ("s", _) => Some("save"),
                ("f", false) => Some("search"),
                ("p", false) => Some("print"),
                ("n", _) => Some("open a window"),
                ("t", _) => Some("open a tab"),
                ("w", _) => Some("close a tab"),
                ("q", false) => Some("quit"),
                ("r", _) => Some("reload"),
                _ => None,
            }
        } else if only(false, false, true) {
            match self.key.as_str() {
                "Tab" => Some("switch windows"),
                "F4" => Some("close a window"),
                _ => None,
            }
        } else {
            None
        };
        if let Some(used) = used {
            return Some(format!(
                "Many apps use {name} to {used}. That won’t work any more."
            ));
        }
        (only(false, true, false) && self.is_for_writing() && self.key != "space")
            .then(|| format!("Some apps use {name} themselves. That won’t work any more."))
    }

    /// Whether many keyboards send another name than the one printed on it.
    pub fn is_often_renamed(&self) -> bool {
        let number = self.key.strip_prefix('F').and_then(|n| n.parse().ok());
        number.is_some_and(|n: u32| n > 12)
    }

    /// What cancels if nothing else was chosen: the same with Shift, or with
    /// another modifier if Shift is part of it already.
    pub fn default_cancel(&self) -> Self {
        if self.is_lone_modifier() {
            // Shift and a modifier would start a recording as well.
            return Self {
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
                key: "Escape".into(),
            };
        }
        let mut cancel = self.clone();
        let m = &mut cancel.modifiers;
        let free = [&mut m.shift, &mut m.ctrl, &mut m.alt, &mut m.logo]
            .into_iter()
            .find(|held| !**held);
        match free {
            Some(free) => *free = true,
            None => m.shift = false,
        }
        cancel
    }
}

impl fmt::Display for Combination {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (name, _) in self.modifiers.each() {
            write!(f, "{name} + ")?;
        }
        f.write_str(&self.key)
    }
}

/// Only what is safe and short enough to show.
fn unknown(word: &str) -> Odd {
    let shown = word.chars().filter(|c| c.is_alphanumeric()).take(20);
    Odd::Unknown(shown.collect())
}

#[derive(Default)]
struct Found {
    modifiers: Modifiers,
    key: Option<String>,
}

impl Found {
    /// `false` if nobody knows that word.
    fn add(&mut self, word: &str) -> Result<bool, Odd> {
        let m = &mut self.modifiers;
        match plain(word).as_str() {
            "super" | "win" | "windows" | "meta" | "logo" | "cmd" | "mod4" => m.logo = true,
            "ctrl" | "control" | "strg" => m.ctrl = true,
            "alt" | "mod1" => m.alt = true,
            "shift" | "umschalt" => m.shift = true,
            _ => {
                let Some(name) = key_name(word) else {
                    return Ok(false);
                };
                if self.key.is_some() {
                    return Err(Odd::TwoKeys);
                }
                self.key = Some(name);
            }
        }
        Ok(true)
    }

    fn finish(self) -> Result<Combination, Odd> {
        let found = Combination {
            modifiers: self.modifiers,
            key: self.key.ok_or(Odd::OnlyModifiers)?,
        };
        if found.is_lone_modifier() && found.modifiers.any() {
            return Err(Odd::NotAlone(found.friendly_key()));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Combination {
        Combination::parse(text).unwrap_or_else(|e| panic!("{text}: {e:?}"))
    }

    const NONE: Modifiers = Modifiers {
        logo: false,
        ctrl: false,
        alt: false,
        shift: false,
    };
    const SUPER: Modifiers = Modifiers { logo: true, ..NONE };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..NONE
    };

    fn press(modifiers: Modifiers, key: &str, types: Option<&str>) -> Result<String, Odd> {
        let pressed = Pressed {
            modifiers,
            key,
            types,
        };
        Combination::from_press(pressed).map(|c| c.to_string())
    }

    #[test]
    fn combinations_are_read_however_they_are_written() {
        for (text, spelling) in [
            ("super+ctrl+space", "SUPER + CTRL + space"),
            ("SUPER + CTRL + space", "SUPER + CTRL + space"),
            ("  space +control+  Win ", "SUPER + CTRL + space"),
            ("super ctrl space", "SUPER + CTRL + space"),
            ("Ctrl-Alt-D", "CTRL + ALT + d"),
            ("Ctrl + Alt + D", "CTRL + ALT + d"),
            ("shift+alt+ctrl+super+x", "SUPER + CTRL + ALT + SHIFT + x"),
            ("Strg + Umschalt + F5", "CTRL + SHIFT + F5"),
            ("F7", "F7"),
            ("f24", "F24"),
            ("insert", "Insert"),
            ("Super + Page Up", "SUPER + Page_Up"),
            ("super page-down", "SUPER + Page_Down"),
            ("super + enter", "SUPER + Return"),
            ("Right Ctrl", "Control_R"),
            ("AltGr", "ISO_Level3_Shift"),
            ("caps lock", "Caps_Lock"),
            ("Super + 1", "SUPER + 1"),
            ("Super + Num 1", "SUPER + KP_End"),
            ("KP_1", "KP_End"),
            ("KP_Add", "KP_Add"),
            ("super + ü", "SUPER + udiaeresis"),
            ("super + Ü", "SUPER + udiaeresis"),
            ("super + odiaeresis", "SUPER + odiaeresis"),
            ("super + dead_circumflex", "SUPER + dead_circumflex"),
            ("Ctrl + +", "CTRL + plus"),
            ("ctrl++", "CTRL + plus"),
            ("+", "plus"),
            ("ctrl + -", "CTRL + minus"),
            ("ctrl + ,", "CTRL + comma"),
            ("XF86AudioPlay", "XF86AudioPlay"),
            ("xf86audiomicmute", "XF86AudioMicMute"),
            ("super + mic mute", "SUPER + XF86AudioMicMute"),
            ("super + code:201", "SUPER + code:201"),
            ("mouse:276", "mouse:276"),
        ] {
            assert_eq!(read(text).to_string(), spelling, "{text}");
        }
    }

    #[test]
    fn what_is_no_combination_is_explained() {
        for (text, odd) in [
            ("", Odd::Nothing),
            ("   ", Odd::Nothing),
            ("super + ctrl", Odd::OnlyModifiers),
            ("super +", Odd::OnlyModifiers),
            ("a + b", Odd::TwoKeys),
            ("super + right ctrl", Odd::NotAlone("Right Ctrl".into())),
            ("super + banana", Odd::Unknown("banana".into())),
            ("F25", Odd::Unknown("F25".into())),
            ("F0", Odd::Unknown("F0".into())),
            ("code:1", Odd::Unknown("code1".into())),
            ("mouse:1", Odd::Unknown("mouse1".into())),
        ] {
            let found = Combination::parse(text);
            assert_eq!(found, Err(odd), "{text}");
            assert!(!found.unwrap_err().explain().is_empty());
        }
    }

    #[test]
    fn nothing_but_known_names_gets_through() {
        for text in [
            "F8\"",
            "F8\")\nos.execute(\"reboot\")",
            "F8\n",
            "\\",
            "\"",
            "]]",
            "--",
            "code:38\", os.exit()",
            "code:+38",
            "mouse:275 -- x",
            "space\0",
            "sp\u{200b}ace",
            "${x}",
            &"super + ".repeat(1000),
            &"x".repeat(100_000),
        ] {
            if let Ok(found) = Combination::parse(text) {
                let written = found.to_string();
                let harmless = |c: char| c.is_ascii_alphanumeric() || " +_:".contains(c);
                assert!(written.chars().all(harmless), "{text:?} became {written:?}");
            }
        }
        let odd = Combination::parse("F8\")os.execute(\"reboot\"").unwrap_err();
        assert!(!odd.explain().contains('"'), "{odd:?}");
    }

    #[test]
    fn every_known_key_survives_being_written_and_read() {
        let named = NAMED.iter().chain(LONE).map(|(n, ..)| (*n).to_owned());
        let special = SPECIAL.iter().map(|(n, ..)| format!("XF86{n}"));
        let signs = SIGNS.iter().chain(LETTERS).map(|(_, n)| (*n).to_owned());
        let functions = (1..=24).map(|n| format!("F{n}"));
        for name in named.chain(special).chain(signs).chain(functions) {
            let key = read(&name);
            assert_eq!(key.to_string(), name);
            if !key.is_lone_modifier() {
                let with = read(&format!("SUPER + SHIFT + {name}"));
                assert_eq!(with.to_string(), format!("SUPER + SHIFT + {name}"));
                // What the window shows can be typed in again.
                assert_eq!(read(&with.friendly()), with, "{}", with.friendly());
            }
            assert_eq!(read(&key.friendly()), key, "{}", key.friendly());
        }
    }

    #[test]
    fn names_for_people() {
        for (text, friendly) in [
            ("SUPER + CTRL + space", "Super + Ctrl + Space"),
            ("CTRL + ALT + d", "Ctrl + Alt + D"),
            ("F8", "F8"),
            ("Page_Up", "Page Up"),
            ("Control_R", "Right Ctrl"),
            ("KP_End", "Num 1"),
            ("SUPER + udiaeresis", "Super + Ü"),
            ("SUPER + ssharp", "Super + ß"),
            ("SUPER + minus", "Super + Minus"),
            ("SUPER + numbersign", "Super + #"),
            ("XF86AudioRaiseVolume", "Volume Up"),
        ] {
            assert_eq!(read(text).friendly(), friendly);
        }
    }

    #[test]
    fn pressed_keys_get_the_names_hyprland_knows() {
        let both = Modifiers {
            logo: true,
            ctrl: true,
            ..NONE
        };
        for (modifiers, key, types, spelling) in [
            (both, "space", None, "SUPER + CTRL + space"),
            (NONE, "f8", None, "F8"),
            (NONE, "f13", None, "F13"),
            (NONE, "xf86tools", None, "XF86Tools"),
            (NONE, "xf86audioplay", None, "XF86AudioPlay"),
            (NONE, "back", None, "XF86Back"),
            (SUPER, "enter", None, "SUPER + Return"),
            (SUPER, "pageup", None, "SUPER + Page_Up"),
            (SUPER, "scroll_lock", None, "SUPER + Scroll_Lock"),
            (SHIFT, "tab", None, "SHIFT + Tab"),
            (CTRL, "d", None, "CTRL + d"),
            (SHIFT, "d", Some("D"), "SHIFT + d"),
            (SUPER, "1", Some("1"), "SUPER + 1"),
            (SUPER, "-", Some("-"), "SUPER + minus"),
            (CTRL, ",", None, "CTRL + comma"),
            // GPUI calls these by their place on an American keyboard.
            (SUPER, "[", Some("ü"), "SUPER + udiaeresis"),
            (SHIFT, "{", Some("Ü"), "SHIFT + udiaeresis"),
            (CTRL, ";", Some("ö"), "CTRL + odiaeresis"),
            (SUPER, "ssharp", Some("ß"), "SUPER + ssharp"),
            (SUPER, "q", Some("й"), "SUPER + q"),
            (SUPER, "dead_acute", None, "SUPER + dead_acute"),
            (SUPER, "add", Some("+"), "SUPER + KP_Add"),
            (SUPER, "begin", None, "SUPER + KP_Begin"),
            // Alt and Ctrl give these two another name.
            (NONE, "sys_req", None, "Print"),
            (CTRL, "break", None, "CTRL + Pause"),
        ] {
            assert_eq!(press(modifiers, key, types).unwrap(), spelling, "{key}");
        }
    }

    #[test]
    fn keys_that_cannot_be_told_are_not_guessed() {
        assert_eq!(
            press(SHIFT, "!", Some("!")),
            Err(Odd::Shifted("!".to_owned()))
        );
        // Shift and é on a French keyboard.
        assert_eq!(
            press(SHIFT, "2", Some("2")),
            Err(Odd::Shifted("2".to_owned()))
        );
        assert_eq!(
            press(SHIFT, "section", Some("§")),
            Err(Odd::Shifted("§".to_owned()))
        );
        // The ^ of a German keyboard, which GPUI takes for a `.
        assert_eq!(press(SUPER, "`", None), Err(Odd::Accent));
        assert_eq!(press(NONE, "control", None), Err(Odd::OnlyModifiers));
        assert!(matches!(
            press(NONE, "hiragana", None),
            Err(Odd::Unknown(_))
        ));
    }

    #[test]
    fn choices_that_hurt_are_mentioned() {
        let warns = |text: &str| read(text).warning(Press::Hold);
        for text in [
            "d",
            "7",
            "space",
            "SHIFT + d",
            "udiaeresis",
            "Return",
            "Num 1",
            "CTRL + c",
            "CTRL + SHIFT + v",
            "CTRL + k",
            "ALT + Tab",
            "ALT + F4",
            "CTRL + ALT + F2",
            "Right Ctrl",
            "AltGr",
            "Caps Lock",
        ] {
            assert!(warns(text).is_some(), "{text}");
        }
        for text in [
            "F8",
            "Insert",
            "Pause",
            "SHIFT + F8",
            "SUPER + CTRL + space",
            "SUPER + c",
            "CTRL + ALT + d",
            "CTRL + space",
            "XF86AudioMicMute",
        ] {
            assert_eq!(warns(text), None, "{text}");
        }
        assert!(warns("CTRL + c").unwrap().contains("copy"));
    }

    #[test]
    fn cancelling_never_clashes_with_talking() {
        for (key, cancel) in [
            ("F8", "SHIFT + F8"),
            ("SUPER + CTRL + space", "SUPER + CTRL + SHIFT + space"),
            ("SHIFT + F8", "CTRL + SHIFT + F8"),
            ("SUPER + SHIFT + space", "SUPER + CTRL + SHIFT + space"),
            ("CTRL + SHIFT + F8", "CTRL + ALT + SHIFT + F8"),
            ("CTRL + ALT + SHIFT + F8", "SUPER + CTRL + ALT + SHIFT + F8"),
            ("SUPER + CTRL + ALT + SHIFT + F8", "SUPER + CTRL + ALT + F8"),
            ("Control_R", "SHIFT + Escape"),
        ] {
            let key = read(key);
            assert_eq!(key.default_cancel().to_string(), cancel);
            assert_ne!(key.default_cancel(), key);
        }
    }
}
