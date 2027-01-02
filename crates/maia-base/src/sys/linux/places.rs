//! Where things are kept, by the XDG base directory rules, and where programs are.

use std::path::{Path, PathBuf};

pub(crate) use super::super::unix::names::{
    QUOTES_IN_NAMES, SPEAKS, VARIABLE, begins_drive, expand, quote, whole,
};

/// The folder of ours in each base directory.
pub(crate) const OUR_CONFIG: &str = "maia";
pub(crate) const OUR_DATA: &str = "maia";
pub(crate) const OUR_STATE: &str = "maia";
pub(crate) const OUR_CACHE: &str = "maia";

/// The person's base directories, when the environment names none.
pub(crate) fn config(home: &Path) -> PathBuf {
    home.join(".config")
}

pub(crate) fn data(home: &Path) -> PathBuf {
    home.join(".local/share")
}

pub(crate) fn state(home: &Path) -> PathBuf {
    home.join(".local/state")
}

/// A session that has one names it.
pub(crate) fn runtime() -> Option<PathBuf> {
    None
}

pub(crate) fn cache(home: &Path) -> PathBuf {
    home.join(".cache")
}

pub(crate) fn thumbnails(cache: &Path) -> PathBuf {
    cache.join("thumbnails")
}

/// The data and the configuration directories of the system, when the environment names none.
pub(crate) fn system_data() -> Vec<PathBuf> {
    vec!["/usr/local/share".into(), "/usr/share".into()]
}

pub(crate) fn system_config() -> Vec<PathBuf> {
    vec!["/etc/xdg".into()]
}

/// What the system is made of, and what everybody's programs and files are in.
pub(crate) fn needed() -> Vec<PathBuf> {
    [
        "/",
        "/bin",
        "/boot",
        "/dev",
        "/efi",
        "/etc",
        "/gnu",
        "/home",
        "/lib",
        "/lib32",
        "/lib64",
        "/media",
        "/mnt",
        "/nix",
        "/opt",
        "/proc",
        "/root",
        "/run",
        "/sbin",
        "/snap",
        "/srv",
        "/sys",
        "/tmp",
        "/usr",
        "/usr/bin",
        "/usr/lib",
        "/usr/lib64",
        "/usr/local",
        "/usr/sbin",
        "/usr/share",
        "/var",
        "/var/home",
        "/var/lib",
    ]
    .map(PathBuf::from)
    .to_vec()
}

/// What the sidebar of the system's file manager has besides the folders everyone has.
pub(crate) fn beside_known(_home: &Path) -> Vec<(&'static str, PathBuf)> {
    Vec::new()
}

/// Where programs are besides `PATH`.
pub(crate) fn more_programs() -> Vec<PathBuf> {
    Vec::new()
}

/// Where only an administrator puts programs. NixOS and Guix keep the setuid copies and the
/// system's programs below /run.
pub(crate) fn trusted_programs() -> Vec<PathBuf> {
    [
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
        "/run/wrappers/bin",
        "/run/setuid-programs",
        "/run/current-system/sw/bin",
        "/run/current-system/profile/bin",
    ]
    .map(PathBuf::from)
    .to_vec()
}

/// The program `name` in `folder`, when it is there and can be run.
pub(crate) fn program_in(folder: &Path, name: &str) -> Option<PathBuf> {
    Some(folder.join(name)).filter(|path| super::disk::is_program(path))
}
