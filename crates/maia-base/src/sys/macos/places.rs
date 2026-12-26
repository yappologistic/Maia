//! Where things are kept, as Apple's File System Programming Guide has it, and where programs are.

use std::path::{Path, PathBuf};

pub(crate) use super::super::unix::names::expand;

/// The folder of ours in each base directory.
pub(crate) const OUR_CONFIG: &str = "Maia";
pub(crate) const OUR_DATA: &str = "Maia/Data";
pub(crate) const OUR_STATE: &str = "Maia/State";
pub(crate) const OUR_CACHE: &str = "Maia";

/// The person's base directories, when the environment names none.
pub(crate) fn config(home: &Path) -> PathBuf {
    home.join("Library/Application Support")
}

pub(crate) fn data(home: &Path) -> PathBuf {
    config(home)
}

pub(crate) fn state(home: &Path) -> PathBuf {
    config(home)
}

pub(crate) fn cache(home: &Path) -> PathBuf {
    home.join("Library/Caches")
}

pub(crate) fn thumbnails(cache: &Path) -> PathBuf {
    cache.join(OUR_CACHE).join("Thumbnails")
}

/// The data and the configuration directories of the system, when the environment names none.
pub(crate) fn system_data() -> Vec<PathBuf> {
    Vec::new()
}

pub(crate) fn system_config() -> Vec<PathBuf> {
    Vec::new()
}

/// Where programs are besides `PATH`: Homebrew's folders and those of `MacPorts`. A program that is
/// opened from the Finder has a `PATH` without them.
pub(crate) fn more_programs() -> Vec<PathBuf> {
    ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
        .map(PathBuf::from)
        .to_vec()
}

/// Where only an administrator puts programs.
pub(crate) fn trusted_programs() -> Vec<PathBuf> {
    ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
        .map(PathBuf::from)
        .to_vec()
}

/// The program `name` in `folder`, when it is there and can be run.
///
/// What Apple's developer tools bring is in `/usr/bin` without them too. Such a program does
/// nothing but ask the person to install them, so the real one is looked for instead.
pub(crate) fn program_in(folder: &Path, name: &str) -> Option<PathBuf> {
    const BROUGHT: [&str; 9] = [
        "git", "python3", "pip3", "make", "clang", "swift", "svn", "gcc", "ld",
    ];
    const TOOLS: [&str; 2] = [
        "/Library/Developer/CommandLineTools/usr/bin",
        "/Applications/Xcode.app/Contents/Developer/usr/bin",
    ];
    if folder == Path::new("/usr/bin") && BROUGHT.contains(&name) {
        let mut real = TOOLS.iter().map(|folder| Path::new(folder).join(name));
        return real.find(|path| super::disk::is_program(path));
    }
    Some(folder.join(name)).filter(|path| super::disk::is_program(path))
}
