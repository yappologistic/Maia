//! Where things are kept, by the XDG base directory rules.

use std::env;
use std::path::{Path, PathBuf};

/// The folder of ours inside each base directory.
const OURS: &str = "maia";

/// The person's home folder; `/` when the system names none.
pub fn home() -> PathBuf {
    env::home_dir()
        .filter(|home| home.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// A base directory from the environment. The specification has relative ones ignored.
fn base(variable: &str, below_home: &str) -> PathBuf {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(below_home))
}

/// `$XDG_CONFIG_HOME`, shared with every program.
pub fn config_home() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config")
}

/// `$XDG_DATA_HOME`, shared with every program.
pub fn data_home() -> PathBuf {
    base("XDG_DATA_HOME", ".local/share")
}

/// `$XDG_STATE_HOME`, shared with every program.
pub fn state_home() -> PathBuf {
    base("XDG_STATE_HOME", ".local/state")
}

/// `$XDG_CACHE_HOME`, shared with every program.
pub fn cache_home() -> PathBuf {
    base("XDG_CACHE_HOME", ".cache")
}

/// `$XDG_RUNTIME_DIR`, when the session has one.
pub fn runtime_dir() -> Option<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// Where programs of this person's own are installed. The specification gives it no variable.
pub fn bin_home() -> PathBuf {
    home().join(".local/bin")
}

/// The data directories of the system, most important first (`$XDG_DATA_DIRS`).
pub fn data_dirs() -> Vec<PathBuf> {
    list("XDG_DATA_DIRS", "/usr/local/share:/usr/share")
}

/// The configuration directories of the system, most important first (`$XDG_CONFIG_DIRS`).
pub fn config_dirs() -> Vec<PathBuf> {
    list("XDG_CONFIG_DIRS", "/etc/xdg")
}

fn list(variable: &str, otherwise: &str) -> Vec<PathBuf> {
    let dirs = env::var_os(variable).filter(|dirs| !dirs.is_empty());
    let dirs = dirs.unwrap_or_else(|| otherwise.into());
    env::split_paths(&dirs)
        .filter(|path| path.is_absolute())
        .collect()
}

/// Settings.
pub fn config_dir() -> PathBuf {
    config_home().join(OURS)
}

/// What the person made: bookmarks, layouts, smart folders.
pub fn data_dir() -> PathBuf {
    data_home().join(OURS)
}

/// What a run leaves for the next one: the session, undo, the crash log.
pub fn state_dir() -> PathBuf {
    state_home().join(OURS)
}

/// What can be made again.
pub fn cache_dir() -> PathBuf {
    cache_home().join(OURS)
}

/// A path as a person writes it: `~`, `~/…` and `$NAME` stand for what they mean.
pub fn expand(typed: &str) -> PathBuf {
    let typed = typed.trim();
    let (mut out, rest) = match typed.strip_prefix('~') {
        Some("") => return home(),
        Some(rest) if rest.starts_with('/') => (home().into_os_string(), rest),
        _ => (std::ffi::OsString::new(), typed),
    };
    let mut pieces = rest.split('$');
    out.push(pieces.next().unwrap_or_default());
    for piece in pieces {
        let end = piece
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(piece.len());
        let (name, after) = piece.split_at(end);
        match env::var_os(name) {
            Some(value) if !name.is_empty() => out.push(value),
            _ => {
                out.push("$");
                out.push(name);
            }
        }
        out.push(after);
    }
    PathBuf::from(out)
}

/// `path` with the home folder written as `~`, for showing.
pub fn short(path: &Path) -> String {
    match path.strip_prefix(home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths_mean_what_a_shell_would_make_of_them() {
        let home = home();
        assert_eq!(expand(" ~ "), home);
        assert_eq!(expand("~/a b"), home.join("a b"));
        assert_eq!(
            expand("$HOME/x"),
            PathBuf::from(env::var_os("HOME").unwrap()).join("x")
        );
        assert_eq!(
            expand("/a/$NOT_A_NAME_ANYONE_SET/b"),
            PathBuf::from("/a/$NOT_A_NAME_ANYONE_SET/b")
        );
        assert_eq!(expand("/price $"), PathBuf::from("/price $"));
        assert_eq!(expand("~other/x"), PathBuf::from("~other/x"));
    }

    #[test]
    fn home_is_written_short() {
        assert_eq!(short(&home()), "~");
        assert_eq!(short(&home().join("a/b")), "~/a/b");
        assert_eq!(short(Path::new("/nowhere/at/all")), "/nowhere/at/all");
    }
}
