use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use rustix::fs::{major, minor};

pub(crate) use super::super::unix::mounts::space;
use crate::mounts::{Mount, written};

/// The kernel's list of what this process sees mounted.
pub(crate) fn all() -> Vec<Mount> {
    written(Path::new("/proc/self/mountinfo"))
}

/// The list says what each is, and no more is to be had here.
pub(crate) fn look(_: &mut Mount) {}

/// Asks the description of the disk.
pub(crate) fn turns(mount: &Mount) -> bool {
    // The volumes of btrfs have numbers of their own, which no disk has.
    let number = number(Path::new(&mount.device)).unwrap_or_else(|_| mount.number.clone());
    let disk = fs::canonicalize(Path::new("/sys/dev/block").join(number)).unwrap_or_default();
    // A partition is described by the disk it is on.
    let described = [Some(disk.as_path()), disk.parent()].into_iter().flatten();
    let turning =
        described.filter_map(|disk| fs::read_to_string(disk.join("queue/rotational")).ok());
    turning.take(1).any(|text| text.trim() == "1")
}

fn number(device: &Path) -> io::Result<String> {
    let about = fs::metadata(device)?;
    if !about.file_type().is_block_device() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let number = about.rdev();
    Ok(format!("{}:{}", major(number), minor(number)))
}

/// Nothing is said of what could be cleared away.
pub(crate) fn clearable(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use crate::files::mounted_within;
    use std::path::Path;

    #[test]
    fn what_is_mounted_below_a_folder_is_found() {
        assert_eq!(mounted_within(Path::new("/proc")), Some("/proc".into()));
        let at = std::env::temp_dir().join(format!("maia-mounts-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        std::os::unix::fs::symlink("/", at.join("top")).unwrap();
        // Through a link to the folder above, but not through one that is itself meant.
        let proc = at.join("top/proc");
        assert_eq!(mounted_within(&proc), Some("/proc".into()));
        assert_eq!(mounted_within(&at.join("top")), None);
        assert_eq!(mounted_within(&at), None);
        std::fs::remove_dir_all(at).unwrap();
    }
}
