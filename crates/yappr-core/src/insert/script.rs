//! The user's own script. It gets the text on its stdin.

use crate::subprocess::is_executable;
use std::path::PathBuf;

/// Why a script can't be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Missing,
    /// It's there, but the system won't run it.
    NotExecutable,
}

/// The file meant by what the user wrote. Without a folder it's in the home
/// folder, because nobody knows which one a service was started in.
pub fn locate(written: &str) -> Option<PathBuf> {
    let written = written.trim();
    let inside = written.strip_prefix("~/").unwrap_or(written);
    if inside.is_empty() {
        return None;
    }
    // An absolute path replaces the home folder.
    Some(PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(inside))
}

/// What is wrong with the script, if anything. Asks the disk, so not for the
/// thread that draws.
pub fn check(written: &str) -> Option<Problem> {
    match locate(written) {
        Some(file) if is_executable(&file) => None,
        Some(file) if file.is_file() => Some(Problem::NotExecutable),
        _ => Some(Problem::Missing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn a_script_is_found_from_the_home_folder() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(locate(" ~/bin/insert "), Some(home.join("bin/insert")));
        assert_eq!(locate("bin/insert"), Some(home.join("bin/insert")));
        assert_eq!(locate("/opt/insert"), Some("/opt/insert".into()));
        assert_eq!(locate("  "), None);
        assert_eq!(locate("~/"), None);
    }

    #[test]
    fn problems_with_a_script_are_told_apart() {
        let temp = crate::paths::testing::Temp::new();
        let file = temp.0.join("insert");
        let written = file.display().to_string();
        assert_eq!(check(&written), Some(Problem::Missing));
        fs::write(&file, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(check(&written), Some(Problem::NotExecutable));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(check(&written), None);
        assert_eq!(check(&temp.0.display().to_string()), Some(Problem::Missing));
    }
}
