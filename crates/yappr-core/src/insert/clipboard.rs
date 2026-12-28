//! The programs that reach the clipboard: `wl-clipboard` on Wayland, `xclip`
//! on X11.

/// Desktops have two. The second one holds what was last selected with the
/// mouse, and many terminals paste it with Shift+Insert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Board {
    Clipboard,
    Selection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access<'a> {
    List,
    /// As this type.
    Read(&'a str),
    Write(&'a str),
    Clear,
}

pub const TEXT: &str = "text/plain;charset=utf-8";

/// The program and its arguments. What to write goes to its stdin.
pub fn command(x11: bool, board: Board, access: Access<'_>) -> (&'static str, Vec<&str>) {
    if x11 {
        return xclip(board, access);
    }
    let (program, mut arguments) = match access {
        Access::List => ("wl-paste", vec!["--list-types"]),
        Access::Read(mime) => ("wl-paste", vec!["--no-newline", "--type", mime]),
        Access::Write(mime) => ("wl-copy", vec!["--type", mime]),
        Access::Clear => ("wl-copy", vec!["--clear"]),
    };
    if board == Board::Selection {
        arguments.insert(0, "--primary");
    }
    (program, arguments)
}

fn xclip(board: Board, access: Access<'_>) -> (&'static str, Vec<&str>) {
    let board = match board {
        Board::Clipboard => "clipboard",
        Board::Selection => "primary",
    };
    let mut arguments = vec!["-selection", board];
    match access {
        Access::List => arguments.extend(["-out", "-target", "TARGETS"]),
        Access::Read(mime) => arguments.extend(["-out", "-target", mime]),
        // It offers only this one type, and X11 apps ask for text by this name.
        Access::Write(mime) if mime.starts_with("text/plain") => {
            arguments.extend(["-in", "-target", "UTF8_STRING"]);
        }
        Access::Write(mime) => arguments.extend(["-in", "-target", mime]),
        Access::Clear => arguments.push("-in"),
    }
    ("xclip", arguments)
}

/// Listed next to the real types, but only for programs to talk to each other.
const NOT_CONTENT: [&str; 4] = ["TARGETS", "MULTIPLE", "TIMESTAMP", "SAVE_TARGETS"];

/// The type a normal paste would have used: text first, then whatever the
/// app listed first.
pub fn preferred_type(list: &str) -> Option<String> {
    let types: Vec<&str> = list
        .lines()
        .map(str::trim)
        .filter(|t| !t.is_empty() && !NOT_CONTENT.contains(t))
        .collect();
    [TEXT, "text/plain", "UTF8_STRING"]
        .iter()
        .find_map(|want| types.iter().find(|t| t.eq_ignore_ascii_case(want)))
        .or(types.first())
        .map(|t| (*t).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_preferred_over_other_types() {
        assert_eq!(
            preferred_type("text/html\ntext/plain\nTEXT\n").as_deref(),
            Some("text/plain")
        );
        assert_eq!(
            preferred_type("TIMESTAMP\nTARGETS\nimage/png\nimage/bmp\n").as_deref(),
            Some("image/png")
        );
        assert_eq!(preferred_type("\n"), None);
    }

    #[test]
    fn x11_has_its_own_program() {
        assert_eq!(
            command(true, Board::Selection, Access::Write(TEXT)),
            (
                "xclip",
                vec!["-selection", "primary", "-in", "-target", "UTF8_STRING"]
            )
        );
        assert_eq!(
            command(false, Board::Clipboard, Access::Write(TEXT)),
            ("wl-copy", vec!["--type", TEXT])
        );
        assert_eq!(
            command(false, Board::Selection, Access::Clear),
            ("wl-copy", vec!["--primary", "--clear"])
        );
    }
}
