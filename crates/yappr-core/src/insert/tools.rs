//! The programs that type and press keys for Yappr, and how to ask each one.
//!
//! What was said only ever goes to their stdin. A tool that can't take it
//! that way, or would leave out half of it, isn't used for typing.

use crate::settings::{Insert, TypingTool};

/// One run of a tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub program: &'static str,
    pub arguments: &'static [&'static str],
    pub input: Option<Vec<u8>>,
    /// It complains with pieces of the text, so its words stay out of the log.
    pub quotes_text: bool,
}

impl Call {
    fn new(program: &'static str, arguments: &'static [&'static str]) -> Self {
        Self {
            program,
            arguments,
            input: None,
            quotes_text: false,
        }
    }

    fn input(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.input = Some(bytes.into());
        self
    }

    fn quotes_text(mut self) -> Self {
        self.quotes_text = true;
        self
    }
}

/// The keys an app pastes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
}

impl Keys {
    /// The ones the user chose. `None` leaves it to the focused app.
    pub fn chosen(way: Insert) -> Option<Self> {
        match way {
            Insert::CtrlV => Some(Self::CtrlV),
            Insert::CtrlShiftV => Some(Self::CtrlShiftV),
            Insert::ShiftInsert => Some(Self::ShiftInsert),
            Insert::Type | Insert::Paste | Insert::Script | Insert::None => None,
        }
    }

    /// Terminals use Ctrl+V for something else.
    pub fn usual(terminal: bool) -> Self {
        if terminal {
            Self::CtrlShiftV
        } else {
            Self::CtrlV
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Type,
    Press,
}

/// Desktops differ in which tools they let type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Kde,
    Gnome,
    /// Hyprland, Sway and everything else on Wayland.
    Wayland,
    X11,
}

impl Session {
    /// `variable` gives the value of an environment variable that isn't empty.
    pub fn of(variable: impl Fn(&str) -> Option<String>) -> Self {
        let wayland = variable("WAYLAND_DISPLAY").is_some()
            || variable("XDG_SESSION_TYPE").is_some_and(|t| t.eq_ignore_ascii_case("wayland"));
        if !wayland && variable("DISPLAY").is_some() {
            return Self::X11;
        }
        match variable("XDG_CURRENT_DESKTOP").map(|d| d.to_uppercase()) {
            Some(desktop) if desktop.contains("KDE") => Self::Kde,
            Some(desktop) if desktop.contains("GNOME") => Self::Gnome,
            None if variable("KDE_SESSION_VERSION").is_some() => Self::Kde,
            _ => Self::Wayland,
        }
    }

    /// What works here, best first. KDE and GNOME don't let `wtype` in.
    fn tools(self, job: Job) -> &'static [TypingTool] {
        use TypingTool::*;
        match self {
            Self::Kde if job == Job::Type => &[Kwtype, Dotool, Ydotool],
            Self::Kde | Self::Gnome => &[Dotool, Ydotool],
            Self::Wayland => &[Wtype, Dotool, Ydotool],
            Self::X11 => &[Xdotool, Dotool, Ydotool],
        }
    }

    /// The one to try if nothing that works here is installed.
    pub fn last_resort(self) -> TypingTool {
        match self {
            Self::X11 => TypingTool::Xdotool,
            _ => TypingTool::Wtype,
        }
    }
}

/// Every tool there is, in the order the window shows them.
pub const ALL: [TypingTool; 5] = [
    TypingTool::Wtype,
    TypingTool::Kwtype,
    TypingTool::Dotool,
    TypingTool::Ydotool,
    TypingTool::Xdotool,
];

/// The program's name. `Auto` isn't one.
pub fn name(tool: TypingTool) -> &'static str {
    match tool {
        TypingTool::Auto => "",
        TypingTool::Wtype => "wtype",
        TypingTool::Kwtype => "kwtype",
        TypingTool::Dotool => "dotool",
        TypingTool::Ydotool => "ydotool",
        TypingTool::Xdotool => "xdotool",
    }
}

/// `kwtype` types text and nothing else.
pub fn can(tool: TypingTool, job: Job) -> bool {
    job == Job::Type || tool != TypingTool::Kwtype
}

/// The chosen tool first, then what else works here.
pub fn order(chosen: TypingTool, session: Session, job: Job) -> Vec<TypingTool> {
    let mut tools = Vec::new();
    if chosen != TypingTool::Auto && can(chosen, job) {
        tools.push(chosen);
    }
    tools.extend(session.tools(job).iter().filter(|t| **t != chosen));
    tools
}

/// How `tool` types `text`, one run after another, or `None` if it would
/// leave something out.
pub fn typing(tool: TypingTool, text: &str) -> Option<Vec<Call>> {
    Some(vec![match tool {
        TypingTool::Auto => return None,
        TypingTool::Wtype => {
            let parts = wtype_parts(text).into_iter();
            return Some(
                parts
                    .map(|part| Call::new("wtype", &["-"]).input(part))
                    .collect(),
            );
        }
        // Only newer ones know this. `insert.rs` asks first.
        TypingTool::Kwtype => Call::new("kwtype", &["--stdin"]).input(text).quotes_text(),
        TypingTool::Dotool => Call::new("dotool", &[])
            .input(dotool_script(text))
            .quotes_text(),
        // It skips every other character without a word.
        TypingTool::Ydotool if !text.chars().all(ydotool_knows) => return None,
        // Version 1.0 takes "-" for the name of a file.
        TypingTool::Ydotool => Call::new("ydotool", &["type", "--file", "/dev/stdin"]).input(text),
        TypingTool::Xdotool => Call::new("xdotool", &["type", "--clearmodifiers", "--file", "-"])
            .input(text)
            .quotes_text(),
    }])
}

/// The numbers of Backspace, Ctrl and Alt on a real keyboard.
const WTYPE_SWALLOWED: [usize; 3] = [14, 29, 56];
/// F1 is the next one.
const WTYPE_LAST: usize = 58;

/// Pieces of `text` that `wtype` can type in one run without losing anything.
///
/// It gives every new character the next number of a key, starting with 1.
/// Chromium, and with it every Electron app, looks at that number unless the
/// character is a plain letter or digit. So the 14th would be Backspace and
/// take the letter before it along, and the 59th would open the help. A new
/// run starts at 1 again.
fn wtype_parts(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut keys: Vec<char> = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        if keys.contains(&c) {
            continue;
        }
        let number = keys.len() + 1;
        let swallowed = !c.is_ascii_alphanumeric() && WTYPE_SWALLOWED.contains(&number);
        if swallowed || number > WTYPE_LAST {
            parts.push(&text[start..at]);
            start = at;
            keys.clear();
        }
        keys.push(c);
    }
    parts.push(&text[start..]);
    parts
}

fn ydotool_knows(c: char) -> bool {
    matches!(c, ' '..='~' | '\n' | '\t')
}

/// Longer lines are more than `dotool` reads at once.
const DOTOOL_LINE: usize = 1000;

/// `dotool` takes one command per line, so a line break in the text would
/// make commands out of what follows. It becomes a key press instead.
fn dotool_script(text: &str) -> String {
    let mut script = String::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            script.push_str("key enter\n");
        }
        let letters: Vec<char> = line.chars().collect();
        for part in letters.chunks(DOTOOL_LINE) {
            script.push_str("type ");
            script.extend(part);
            script.push('\n');
        }
    }
    script
}

/// Whether the tool said that it left characters out. It doesn't count that
/// as a failure itself.
pub fn left_something_out(tool: TypingTool, complaint: &str) -> bool {
    match tool {
        TypingTool::Dotool => {
            complaint.contains("impossible character") || complaint.contains("invalid character")
        }
        TypingTool::Xdotool => complaint.contains("skipping"),
        _ => false,
    }
}

/// `--clearmodifiers` presses held keys again when `xdotool` is done. Someone
/// who let go of one in the meantime would be stuck with it.
pub fn let_go() -> Call {
    let arguments = &[
        "keyup",
        "Control_L",
        "Control_R",
        "Shift_L",
        "Shift_R",
        "Alt_L",
        "Alt_R",
        "Super_L",
        "Super_R",
    ];
    Call::new("xdotool", arguments)
}

/// How `tool` presses `keys`. Before version 1.0 `ydotool` took names for
/// keys, and since then it takes their numbers.
pub fn pressing(tool: TypingTool, keys: Keys, old_ydotool: bool) -> Option<Call> {
    use Keys::*;
    Some(match tool {
        TypingTool::Auto | TypingTool::Kwtype => return None,
        TypingTool::Wtype => Call::new(
            "wtype",
            match keys {
                CtrlV => &["-M", "ctrl", "-k", "v", "-m", "ctrl"],
                CtrlShiftV => &[
                    "-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl",
                ],
                ShiftInsert => &["-M", "shift", "-k", "Insert", "-m", "shift"],
            },
        ),
        TypingTool::Dotool => Call::new("dotool", &[]).input(match keys {
            CtrlV => "key ctrl+v\n",
            CtrlShiftV => "key ctrl+shift+v\n",
            ShiftInsert => "key shift+insert\n",
        }),
        TypingTool::Ydotool if old_ydotool => Call::new(
            "ydotool",
            match keys {
                CtrlV => &["key", "ctrl+v"],
                CtrlShiftV => &["key", "ctrl+shift+v"],
                ShiftInsert => &["key", "shift+insert"],
            },
        ),
        TypingTool::Ydotool => Call::new(
            "ydotool",
            match keys {
                CtrlV => &["key", "29:1", "47:1", "47:0", "29:0"],
                CtrlShiftV => &["key", "29:1", "42:1", "47:1", "47:0", "42:0", "29:0"],
                ShiftInsert => &["key", "42:1", "110:1", "110:0", "42:0"],
            },
        ),
        TypingTool::Xdotool => Call::new(
            "xdotool",
            match keys {
                CtrlV => &["key", "--clearmodifiers", "ctrl+v"],
                CtrlShiftV => &["key", "--clearmodifiers", "ctrl+shift+v"],
                ShiftInsert => &["key", "--clearmodifiers", "shift+Insert"],
            },
        ),
    })
}

/// Tells the two kinds of `ydotool` apart by what `ydotool key --help` says.
pub fn is_old_ydotool(help: &str) -> bool {
    let help = help.to_lowercase();
    let new = help.contains("<keycode>:<pressed>") || help.contains("keycodes");
    !new && (help.contains("separated by plus") || help.contains("<key sequence>"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use TypingTool::*;

    fn session(variables: &[(&str, &str)]) -> Session {
        Session::of(|name| {
            let found = variables.iter().find(|(n, _)| *n == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn desktops_are_recognised() {
        let wayland = ("WAYLAND_DISPLAY", "wayland-1");
        let desktop = |name| session(&[wayland, ("DISPLAY", ":0"), ("XDG_CURRENT_DESKTOP", name)]);
        assert_eq!(desktop("Hyprland"), Session::Wayland);
        assert_eq!(desktop("sway"), Session::Wayland);
        assert_eq!(desktop("KDE"), Session::Kde);
        assert_eq!(desktop("ubuntu:GNOME"), Session::Gnome);
        assert_eq!(
            session(&[wayland, ("KDE_SESSION_VERSION", "6")]),
            Session::Kde
        );
        // Left over from another session.
        let both = [
            wayland,
            ("XDG_CURRENT_DESKTOP", "Hyprland"),
            ("KDE_SESSION_VERSION", "6"),
        ];
        assert_eq!(session(&both), Session::Wayland);
        assert_eq!(session(&[("DISPLAY", ":0")]), Session::X11);
        assert_eq!(session(&[]), Session::Wayland);
    }

    #[test]
    fn each_desktop_has_its_own_order() {
        let auto = |session, job| order(Auto, session, job);
        assert_eq!(auto(Session::Wayland, Job::Type), [Wtype, Dotool, Ydotool]);
        assert_eq!(auto(Session::Wayland, Job::Press), [Wtype, Dotool, Ydotool]);
        assert_eq!(auto(Session::Kde, Job::Type), [Kwtype, Dotool, Ydotool]);
        assert_eq!(auto(Session::Kde, Job::Press), [Dotool, Ydotool]);
        assert_eq!(auto(Session::Gnome, Job::Type), [Dotool, Ydotool]);
        assert_eq!(auto(Session::X11, Job::Type), [Xdotool, Dotool, Ydotool]);
    }

    #[test]
    fn the_chosen_tool_comes_first() {
        assert_eq!(
            order(Ydotool, Session::Wayland, Job::Type),
            [Ydotool, Wtype, Dotool]
        );
        assert_eq!(
            order(Kwtype, Session::Kde, Job::Press),
            [Dotool, Ydotool],
            "kwtype can't press keys"
        );
    }

    #[test]
    fn text_never_becomes_an_argument() {
        for tool in ALL {
            let calls = typing(tool, "secret").unwrap();
            assert_eq!(calls.len(), 1, "{tool:?}");
            for call in calls {
                assert!(!call.arguments.iter().any(|a| a.contains("secret")));
                let input = String::from_utf8(call.input.unwrap()).unwrap();
                assert!(input.contains("secret"), "{tool:?}");
            }
        }
    }

    #[test]
    fn wtype_never_uses_a_key_that_swallows_the_character() {
        let everything: String = ('!'..='~').chain('¡'..='ÿ').chain('“'..='„').collect();
        let backwards: String = everything.chars().rev().collect();
        let texts = [
            "",
            "The quick brown fox jumps over the lazy dog. Pack my box. Again.",
            "Ich komme dann später.",
            "Über größere Straßen fahren wöchentlich fünfzig Busse, um 7:45 Uhr!\n",
            &everything,
            &backwards,
        ];
        for text in texts {
            let parts = wtype_parts(text);
            assert_eq!(parts.concat(), text);
            for part in parts {
                let mut keys = Vec::new();
                for c in part.chars() {
                    if !keys.contains(&c) {
                        keys.push(c);
                    }
                }
                assert!(keys.len() <= WTYPE_LAST);
                for number in WTYPE_SWALLOWED {
                    let c = keys.get(number - 1);
                    assert!(c.is_none_or(char::is_ascii_alphanumeric), "{c:?}");
                }
            }
        }
    }

    #[test]
    fn wtype_only_starts_again_where_it_has_to() {
        assert_eq!(wtype_parts("abcdefghijklmnop."), ["abcdefghijklmnop."]);
        assert_eq!(
            wtype_parts("abcdefghijklm, abc, yes"),
            ["abcdefghijklm", ", abc, yes"]
        );
    }

    #[test]
    fn line_breaks_never_become_dotool_commands() {
        assert_eq!(
            dotool_script("one\nkey super+l\r\n\n  two\rclick left"),
            "type one\nkey enter\ntype key super+l\nkey enter\nkey enter\ntype   two\n\
             key enter\ntype click left\n"
        );
        assert_eq!(dotool_script(""), "");
    }

    #[test]
    fn long_lines_reach_dotool_in_parts() {
        let long = "ü".repeat(DOTOOL_LINE * 2 + 1);
        let script = dotool_script(&long);
        assert_eq!(script.lines().count(), 3);
        assert_eq!(script.replace("type ", "").replace('\n', ""), long);
    }

    #[test]
    fn ydotool_only_gets_what_it_can_type() {
        assert!(typing(Ydotool, "Plain: \"text\", 100 %!\n\tOK~").is_some());
        for text in ["grüße", "it’s", "日本", "\u{1b}[A"] {
            assert_eq!(typing(Ydotool, text), None, "{text:?}");
        }
    }

    #[test]
    fn both_kinds_of_ydotool_are_told_apart() {
        // From 0.1.8 and 1.0.4.
        assert!(is_old_ydotool(
            "Usage: key [--delay <ms>] [--key-delay <ms>] <key sequence> ...\n\
             Each key sequence can be any number of modifiers and keys, separated by plus (+)\n"
        ));
        assert!(!is_old_ydotool(
            "Usage: key [OPTION]... [KEYCODES]...\nEmit key events.\n\
             since there's no way to know how many keyboard layouts are there in the world,\n\
             we're using raw keycodes now.\n\nSyntax: <keycode>:<pressed>\n"
        ));
        assert!(!is_old_ydotool("failed to connect socket"));
        let arguments = |old| pressing(Ydotool, Keys::ShiftInsert, old).unwrap().arguments;
        assert_eq!(arguments(true), ["key", "shift+insert"]);
        assert_eq!(arguments(false), ["key", "42:1", "110:1", "110:0", "42:0"]);
    }

    #[test]
    fn skipped_characters_are_noticed() {
        assert!(left_something_out(
            Dotool,
            "dotool: WARNING: impossible character for layout: ü"
        ));
        assert!(left_something_out(
            Xdotool,
            "I don't know which key produces 'ü', skipping."
        ));
        assert!(!left_something_out(Dotool, ""));
    }
}
