//! Where things are kept, by the known folders of the system, and where programs are.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The folder of ours in each base directory. All but the settings are in one, which stays on
/// this computer.
pub(crate) const OUR_CONFIG: &str = "Maia";
pub(crate) const OUR_DATA: &str = r"Maia\Data";
pub(crate) const OUR_STATE: &str = r"Maia\State";
pub(crate) const OUR_CACHE: &str = r"Maia\Cache";

fn folder(variable: &str, otherwise: PathBuf) -> PathBuf {
    let named = env::var_os(variable).map(PathBuf::from);
    named.filter(|path| path.is_absolute()).unwrap_or(otherwise)
}

/// The person's base directories.
pub(crate) fn config(home: &Path) -> PathBuf {
    folder("APPDATA", home.join(r"AppData\Roaming"))
}

pub(crate) fn data(home: &Path) -> PathBuf {
    folder("LOCALAPPDATA", home.join(r"AppData\Local"))
}

pub(crate) fn state(home: &Path) -> PathBuf {
    data(home)
}

pub(crate) fn cache(home: &Path) -> PathBuf {
    data(home)
}

pub(crate) fn thumbnails(cache: &Path) -> PathBuf {
    cache.join(OUR_CACHE).join("Thumbnails")
}

/// The data and the configuration directories of the system.
pub(crate) fn system_data() -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn system_config() -> Vec<PathBuf> {
    Vec::new()
}

/// Where programs are besides `PATH`.
pub(crate) fn more_programs() -> Vec<PathBuf> {
    Vec::new()
}

/// The folder of the system's own programs.
fn system() -> PathBuf {
    folder("SystemRoot", r"C:\Windows".into()).join("System32")
}

/// Where only an administrator puts programs.
pub(crate) fn trusted_programs() -> Vec<PathBuf> {
    vec![system()]
}

/// The program `name` in `folder`, when it is there and can be run.
///
/// Some programs of the system have the name of others: its `convert` changes disks, not pictures.
/// In the folder of the shop a program that is not installed is a name that opens the shop.
pub(crate) fn program_in(folder: &Path, name: &str) -> Option<PathBuf> {
    const NAMESAKES: [&str; 6] = ["bash", "convert", "find", "sort", "timeout", "tree"];
    if NAMESAKES.contains(&name) && folder.starts_with(system()) {
        return None;
    }
    if name.starts_with("python") && folder.ends_with("WindowsApps") {
        return None;
    }
    let whole = Path::new(name)
        .extension()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("exe"));
    let path = if whole {
        folder.join(name)
    } else {
        folder.join(format!("{name}.exe"))
    };
    Some(path).filter(|path| super::disk::is_program(path))
}

/// `text` with the variables that it names, as `%NAME%`, replaced by what they hold.
pub(crate) fn expand(text: &str) -> OsString {
    let mut out = OsString::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out.push(before);
        rest = after;
        match after.split_once('%') {
            Some((name, behind)) if env::var_os(name).is_some_and(|value| !value.is_empty()) => {
                out.push(env::var_os(name).unwrap_or_default());
                rest = behind;
            }
            _ => out.push("%"),
        }
    }
    out.push(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_known_are_replaced() {
        let root = env::var("SystemRoot").unwrap();
        assert_eq!(expand(r"%SystemRoot%\x"), format!(r"{root}\x").as_str());
        assert_eq!(
            expand("100% of %NOBODY_SET_THIS%/b"),
            "100% of %NOBODY_SET_THIS%/b"
        );
    }

    #[test]
    fn programs_that_only_share_a_name_are_not_found() {
        assert!(program_in(&system(), "cmd").is_some_and(|path| path.ends_with("cmd.exe")));
        assert!(program_in(&system(), "cmd.exe").is_some());
        assert_eq!(program_in(&system(), "convert"), None);
        assert_eq!(program_in(&system(), "drivers"), None);
    }
}
