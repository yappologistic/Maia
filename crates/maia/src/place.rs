//! What a tab can show besides a folder: the drives, the GitHub page, and drives that are not
//! mounted. Their paths begin with a word that no folder's does, since that begins at the top or with the
//! letter of a drive.

use std::path::{Path, is_separator};

/// The drives of this computer.
pub const COMPUTER: &str = "maia:computer";
/// The person's own page of their work on GitHub.
pub const GITHUB: &str = "maia:github";
/// A drive that is not mounted; its device follows.
const DRIVE: &str = "maia:drive:";

/// Whether `path` is [`COMPUTER`].
pub fn is_computer(path: &Path) -> bool {
    path.as_os_str() == COMPUTER
}

/// Whether `path` is [`GITHUB`].
pub fn is_github(path: &Path) -> bool {
    path.as_os_str() == GITHUB
}

/// Whether nothing on the disk is behind `path`, so that nothing can be written there.
pub fn is_drawn(path: &Path) -> bool {
    is_computer(path) || is_github(path)
}

/// The device of a drive that is not mounted.
pub fn unmounted(path: &Path) -> Option<&str> {
    path.to_str()?.strip_prefix(DRIVE)
}

/// The path that stands for the drive `device` while it is not mounted.
pub fn of_drive(device: &str) -> std::path::PathBuf {
    format!("{DRIVE}{device}").into()
}

/// What a place is called on its tab and in the title.
pub fn name(path: &Path) -> String {
    if is_computer(path) {
        return "Computer".into();
    }
    if is_github(path) {
        return "GitHub".into();
    }
    if path == maia_base::paths::home() {
        return "Home".into();
    }
    path.file_name().map_or_else(
        // "/", or "C:" without the line that ends it.
        || {
            let top = path.display().to_string();
            let short = top.trim_end_matches(is_separator);
            if short.is_empty() {
                top
            } else {
                short.to_owned()
            }
        },
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn only_drawn_places_have_nothing_behind_them() {
        for (path, computer, github, device) in [
            (COMPUTER, true, false, None),
            (GITHUB, false, true, None),
            ("maia:drive:/dev/sdb1", false, false, Some("/dev/sdb1")),
            ("/maia:computer", false, false, None),
            ("/", false, false, None),
        ] {
            let path = Path::new(path);
            assert_eq!(is_computer(path), computer, "{path:?}");
            assert_eq!(is_github(path), github, "{path:?}");
            assert_eq!(is_drawn(path), computer || github, "{path:?}");
            assert_eq!(unmounted(path), device, "{path:?}");
        }
        assert_eq!(of_drive("/dev/sdb1"), PathBuf::from("maia:drive:/dev/sdb1"));
    }

    #[test]
    fn places_have_names() {
        assert_eq!(name(Path::new(COMPUTER)), "Computer");
        assert_eq!(name(Path::new("/")), "/");
        assert_eq!(name(Path::new("/usr/share")), "share");
    }
}
