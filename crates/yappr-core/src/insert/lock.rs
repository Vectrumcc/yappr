//! Whether the screen is locked. Someone at the keyboard knows that. Someone
//! with a phone in another room doesn't, and the text would end up in the
//! field for the password.

use super::Environment;
use crate::{
    desktop::{is_gnome, variable},
    gnome::bus::{Bus, Object},
    subprocess,
};
use std::{fs, process::Command, time::Duration};

const ANSWER: Duration = Duration::from_millis(1500);

/// The programs that lock other compositors. They only run while they do.
const LOCKERS: [&str; 6] = [
    "swaylock",
    "gtklock",
    "waylock",
    "hyprlock",
    "swaylock-effect",
    "physlock",
];

/// `None` if nobody knows, which should be taken for a yes.
pub fn is_locked(environment: &Environment) -> Option<bool> {
    let own: Environment = std::env::vars().collect();
    let get = |name: &str| variable(environment, name).or_else(|| variable(&own, name));
    if get("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        // logind isn't told by every program that locks Hyprland.
        let mut command = Command::new("hyprctl");
        command.envs(environment.iter().cloned());
        command.args(["-j", "locked"]);
        let output = subprocess::run(command, None, ANSWER).ok()?;
        return yes_or_no(&String::from_utf8_lossy(&output.stdout));
    }
    let desktop = get("XDG_CURRENT_DESKTOP")?.to_uppercase();
    let saver = if is_gnome(environment) || is_gnome(&own) {
        Object::new("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver")
    } else if desktop.split(':').any(|n| n == "KDE") {
        Object::new(
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
        )
    } else {
        return Some(runs_locker());
    };
    let both: Environment = environment.iter().chain(&own).cloned().collect();
    async_io::block_on(async {
        let bus = Bus::session(&both, ANSWER).await.ok()?;
        bus.call(&saver, &saver.app, "GetActive", &()).await.ok()
    })
}

/// Hyprland says `{"locked": true}`, or only the word.
fn yes_or_no(answer: &str) -> Option<bool> {
    match (answer.contains("true"), answer.contains("false")) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

fn runs_locker() -> bool {
    let processes = fs::read_dir("/proc").into_iter().flatten().flatten();
    processes
        .filter_map(|p| fs::read_to_string(p.path().join("comm")).ok())
        // The kernel cuts names after 15 letters.
        .any(|name| LOCKERS.iter().any(|l| name.trim() == &l[..l.len().min(15)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_that_makes_no_sense_is_no_answer() {
        assert_eq!(yes_or_no(r#"{"locked": true}"#), Some(true));
        assert_eq!(yes_or_no("{\n    \"locked\": false\n}\n"), Some(false));
        assert_eq!(yes_or_no("false"), Some(false));
        for odd in ["", "unknown request", "true or false"] {
            assert_eq!(yes_or_no(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_desktop_that_does_not_answer_counts_as_locked() {
        let environment = vec![
            ("XDG_CURRENT_DESKTOP".to_owned(), "GNOME".to_owned()),
            (
                "DBUS_SESSION_BUS_ADDRESS".to_owned(),
                "unix:path=/nonexistent/bus".to_owned(),
            ),
        ];
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
            assert_eq!(is_locked(&environment), None);
        }
    }
}
