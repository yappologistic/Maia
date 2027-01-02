//! Where the disks of this computer and the shares of others are, and how full they are.

use std::path::{Path, PathBuf};

use crate::sys::mounts as system;

/// A file system and the folder it appears in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mount {
    /// The device, or the address of a share.
    pub device: String,
    /// The folder it appears in.
    pub path: PathBuf,
    /// Its file system, as the system calls it.
    pub kind: String,
    /// What a person called it, where the system says so.
    pub label: String,
    /// Whether all of the file system is there, or a volume of it, and not one of its folders
    /// that was made to appear in a second place.
    pub is_whole: bool,
    /// Whether a person thinks of it as a drive: one of the system's, another disk, what was
    /// plugged in, or a share.
    pub is_drive: bool,
    /// Whether it is a disk of this computer, which answers when it is asked.
    pub is_disk: bool,
    /// Whether it is at the other end of a network, where asking for a file can take for ever.
    pub is_remote: bool,
    /// What tells its file system from the others that are mounted now.
    pub number: String,
    /// The path in its file system that is seen there.
    pub root: PathBuf,
}

impl Mount {
    /// Asks the disk for its label and its file system where the list does not have them. It can
    /// take long to answer.
    pub fn look(&mut self) {
        system::look(self);
    }

    /// Whether it turns, so that it is slow to jump about on. Asks the system, once is enough.
    pub fn turns(&self) -> bool {
        system::turns(self)
    }
}

/// Everything that is mounted. This asks no disk.
pub fn all() -> Vec<Mount> {
    system::all()
}

/// Of all `mounts` the ones a person thinks of as drives, each once.
pub fn drives(mounts: Vec<Mount>) -> Vec<Mount> {
    let mut shown: Vec<Mount> = Vec::new();
    for mount in mounts.into_iter().filter(|mount| mount.is_drive) {
        let is_same = |known: &Mount| known.number == mount.number && known.root == mount.root;
        if let Some(hidden) = shown.iter_mut().find(|known| known.path == mount.path) {
            *hidden = mount;
        } else if !shown.iter().any(is_same) {
            shown.push(mount);
        }
    }
    shown
}

/// The mount `path` is on: the one with the longest folder. The last of several on one folder
/// hides the others.
pub fn holding<'a>(mounts: &'a [Mount], path: &Path) -> Option<&'a Mount> {
    mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.path))
        .max_by_key(|mount| mount.path.as_os_str().len())
}

/// The folder at the top of what `path` is on. A share that is only an address has one too.
pub fn top<'a>(mounts: &'a [Mount], path: &'a Path) -> &'a Path {
    match holding(mounts, path) {
        Some(mount) => &mount.path,
        None => path.ancestors().last().unwrap_or(path),
    }
}

/// Whether asking for `path` can take for ever. What is on nothing that is mounted here is the
/// address of a share.
pub fn is_remote(mounts: &[Mount], path: &Path) -> bool {
    holding(mounts, path).is_none_or(|mount| mount.is_remote)
}

/// Bytes in all and bytes free on the file system `path` is on. Asks it, so a dead share blocks.
pub fn space(path: &Path) -> Option<(u64, u64)> {
    system::space(path).ok()
}

/// The same with what the system would clear away for somebody who needs the room, which Finder
/// counts as available: caches, and what is kept in iCloud too. `None` where the system does not
/// say, which it does on macOS alone. It may take a moment.
pub fn space_with_clearable(path: &Path) -> Option<(u64, u64)> {
    let (all, free) = space(path)?;
    let more = system::clearable(path)?;
    // For a disk that has nothing to clear it says none at all.
    Some((all, more.clamp(free.min(all), all)))
}

/// The mounts written in the file at `table` as Linux lists its own, for made-up ones too.
pub fn written(table: &Path) -> Vec<Mount> {
    let text = crate::files::read_start(table, table::LONGEST).unwrap_or_default();
    table::read(&text)
}

mod table;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_has_a_drive_that_the_tests_are_on() {
        let here = std::env::temp_dir();
        let mounts = all();
        let mut mount = holding(&mounts, &here).unwrap().clone();
        assert!(!is_remote(&mounts, &here));
        assert_eq!(top(&mounts, &here), mount.path);
        mount.look();
        assert!(!mount.kind.is_empty(), "{mount:?}");
        mount.turns();
        assert_ne!(drives(mounts).len(), 0);
        let (all, free) = space(&here).unwrap();
        assert!(all > 0 && all >= free);
        assert_eq!(space(&here.join("none/at/all")), None);
        if let Some((same, more)) = space_with_clearable(&here) {
            assert!(same == all && more > 0 && more <= all);
        }
        let file = std::env::current_exe().unwrap();
        assert!(space(&file).is_some(), "a file is on a drive too");
    }

    #[test]
    fn what_is_mounted_nowhere_is_a_share() {
        let far = Path::new("//server/share/a/b");
        assert!(is_remote(&[], far));
        assert_eq!(top(&[], far), far.ancestors().last().unwrap());
    }
}
