//! Finding the desktop. The service can start before anyone has logged in,
//! and then the variables that point to the screen aren't there yet.

use std::{
    collections::HashMap,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};
use yappr_core::{insert::Environment, subprocess};

const NAMES: [&str; 8] = [
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DISPLAY",
    // For xdotool.
    "XAUTHORITY",
    "XDG_CURRENT_DESKTOP",
    "HYPRLAND_INSTANCE_SIGNATURE",
    "SWAYSOCK",
    // GNOME, music and videos are reached over D-Bus.
    "DBUS_SESSION_BUS_ADDRESS",
];

/// The variables of a Wayland session that answers. Takes a moment, so not
/// for the thread that draws.
pub fn find() -> Option<Environment> {
    let own: HashMap<String, String> = NAMES
        .iter()
        .filter_map(|n| Some(((*n).to_owned(), std::env::var(n).ok()?)))
        .collect();
    let runtime = PathBuf::from(own.get("XDG_RUNTIME_DIR")?);
    if answers(&own, &runtime) {
        return Some(own.into_iter().collect());
    }
    // Most desktops tell systemd about themselves.
    let mut command = Command::new("systemctl");
    command.args(["--user", "show-environment"]);
    if let Ok(output) = subprocess::run(command, None, Duration::from_secs(3)) {
        let mut theirs = own.clone();
        theirs.extend(parse(&String::from_utf8_lossy(&output.stdout)));
        if answers(&theirs, &runtime) {
            return Some(theirs.into_iter().collect());
        }
    }
    let mut found = own;
    let socket = sockets(&runtime)
        .into_iter()
        .find(|name| UnixStream::connect(runtime.join(name)).is_ok())?;
    found.insert("WAYLAND_DISPLAY".into(), socket);
    if let Some(signature) = newest(&runtime.join("hypr")) {
        found.insert("HYPRLAND_INSTANCE_SIGNATURE".into(), signature);
    }
    Some(found.into_iter().collect())
}

fn answers(variables: &HashMap<String, String>, runtime: &Path) -> bool {
    // An absolute path stays as it is.
    variables
        .get("WAYLAND_DISPLAY")
        .is_some_and(|display| UnixStream::connect(runtime.join(display)).is_ok())
}

fn parse(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(name, _)| NAMES.contains(name) && *name != "XDG_RUNTIME_DIR")
        .map(|(name, value)| (name.to_owned(), value.trim_matches('"').to_owned()))
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

fn sockets(runtime: &Path) -> Vec<String> {
    let mut found: Vec<_> = names(runtime)
        .into_iter()
        .filter(|n| n.starts_with("wayland-") && !n.ends_with(".lock"))
        .collect();
    found.sort();
    found
}

fn newest(dir: &Path) -> Option<String> {
    names(dir).into_iter().max_by_key(|n| {
        std::fs::metadata(dir.join(n))
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemd_knows_the_session() {
        let found = parse(
            "HOME=/home/me\nWAYLAND_DISPLAY=wayland-1\nXDG_CURRENT_DESKTOP=\"Hyprland\"\nDBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1/bus\n",
        );
        assert_eq!(found.len(), 3);
        assert_eq!(found["WAYLAND_DISPLAY"], "wayland-1");
        assert_eq!(found["XDG_CURRENT_DESKTOP"], "Hyprland");
        assert_eq!(
            found["DBUS_SESSION_BUS_ADDRESS"],
            "unix:path=/run/user/1/bus"
        );
    }
}
