//! Whether the Recycle Bin has room for something. The system does not ask before it deletes what
//! is too large for it, nor says that it will, so that is found out here.

use std::fs;
use std::io;
use std::path::Path;

use windows::core::HSTRING;

use super::super::wide;
use super::bins;
use crate::mounts;

/// What a file takes on most disks is a multiple of this.
const BLOCK: u64 = 4 << 10;
/// Without a word from the person or the system a bin takes about a sixteenth of its disk. This
/// part of it is surely taken.
const PART_OF_DISK: u64 = 32;

/// An error when the bin is too small for what is at `path`, or not all of that can be looked at.
pub(super) fn check(path: &Path) -> io::Result<()> {
    let top = bins::top(path).ok_or_else(|| io::Error::other("its disk is not known"))?;
    let about = fs::symlink_metadata(wide::whole(path)?)?;
    let capacity = capacity(&top).unwrap_or_default();
    // A file is as long as it says. A folder may be about to grow.
    let most = if about.is_dir() {
        capacity / 2
    } else {
        capacity - capacity / 8
    };
    if fits(path, &about, most)? {
        Ok(())
    } else {
        let text = "it is too large for the Recycle Bin of its disk";
        Err(io::Error::other(text))
    }
}

/// How many bytes the bin of the disk with the highest folder `top` holds at the least.
fn capacity(top: &HSTRING) -> Option<u64> {
    let (disk, _) = mounts::space(Path::new(&top.to_os_string()))?;
    let own = bins::settings(top).and_then(|key| bins::number(bins::OWN, &key, "MaxCapacity"));
    let own = own.map_or(disk / PART_OF_DISK, |megabytes| u64::from(megabytes) << 20);
    // Whoever runs the computer can allow less.
    let allowed = bins::rule("RecycleBinSize");
    let allowed = allowed.map_or(own, |percent| disk / 100 * u64::from(percent));
    Some(own.min(allowed))
}

/// Whether what is at `path` takes no more than `most` bytes. A link is one itself. An error when
/// not all can be looked at.
fn fits(path: &Path, about: &fs::Metadata, most: u64) -> io::Result<bool> {
    let blocks = |about: &fs::Metadata| about.len().max(1).next_multiple_of(BLOCK);
    let mut size = blocks(about);
    let mut folders = Vec::new();
    if about.is_dir() {
        folders.push(wide::whole(path)?);
    }
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let about = entry.metadata()?;
            size = size.saturating_add(blocks(&about));
            if size > most {
                return Ok(false);
            }
            if about.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    Ok(size <= most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_measured_with_all_in_it() {
        let folder = std::env::temp_dir().join(format!("maia-room-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("in")).unwrap();
        fs::write(folder.join("in/a"), [0; 5000]).unwrap();
        fs::write(folder.join("b"), "").unwrap();
        let fits = |most| fits(&folder, &fs::symlink_metadata(&folder).unwrap(), most).unwrap();
        assert!(fits(5 * BLOCK) && !fits(5 * BLOCK - 1));
        fs::remove_dir_all(folder).unwrap();
    }
}
