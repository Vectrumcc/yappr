//! Which desktop this is. Nearly everything works the same everywhere. What
//! GNOME needs is in `gnome`.

use crate::insert::Environment;

pub fn variable<'a>(environment: &'a Environment, name: &str) -> Option<&'a str> {
    environment
        .iter()
        .find(|(n, value)| n == name && !value.is_empty())
        .map(|(_, value)| value.as_str())
}

pub fn is_gnome(environment: &Environment) -> bool {
    variable(environment, "XDG_CURRENT_DESKTOP").is_some_and(names_gnome)
}

/// Distributions put their own name in front, as in "ubuntu:GNOME". Budgie
/// says "Budgie:GNOME", but its windows are managed by something else.
fn names_gnome(names: &str) -> bool {
    let has = |wanted: &str| names.split(':').any(|n| n.eq_ignore_ascii_case(wanted));
    has("GNOME") && !has("Budgie")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_is_found_behind_other_names() {
        for names in ["GNOME", "ubuntu:GNOME", "GNOME-Classic:GNOME", "pop:gnome"] {
            assert!(names_gnome(names), "{names}");
        }
        for names in [
            "Hyprland",
            "sway",
            "KDE",
            "Budgie:GNOME",
            "",
            "GNOME-Flashback",
        ] {
            assert!(!names_gnome(names), "{names}");
        }
    }

    #[test]
    fn an_empty_variable_counts_as_missing() {
        let environment = vec![("A".to_owned(), String::new()), ("B".into(), "b".into())];
        assert_eq!(variable(&environment, "A"), None);
        assert_eq!(variable(&environment, "B"), Some("b"));
        assert!(!is_gnome(&environment));
    }
}
