//! Whether the Recycle Bin has room for something. The system does not ask before it deletes what
//! is too large for it, nor says that it will, so that is found out here.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use windows::Win32::Foundation::MAX_PATH;
use windows::core::HSTRING;

use super::super::wide;
use super::bins;
use crate::mounts;

/// What a file takes on most disks is a multiple of this.
const BLOCK: u64 = 4 << 10;
/// Without a word from the person or the system a bin takes a twentieth of its disk and more. This
/// part of it is surely taken.
const PART_OF_DISK: u64 = 32;
/// The letters that come before the name of something in the bin: `C:\$Recycle.Bin\`, the number of
/// the person and `\$RABCDEF`, with some to spare.
const BIN: usize = 90;

/// What the bin of each disk holds, and how much of that was taken in one go. What went first would
/// make room for the rest, and be gone.
#[derive(Default)]
pub(super) struct Room(HashMap<HSTRING, (u64, u64)>);

impl Room {
    /// Takes the room for what is at `path`, or says why the bin does not hold it.
    pub(super) fn take(&mut self, path: &Path) -> io::Result<()> {
        let top = bins::top(path).ok_or_else(|| io::Error::other("its disk is not known"))?;
        let about = fs::symlink_metadata(wide::whole(path)?)?;
        let known = self.0.entry(top);
        let (capacity, taken) =
            known.or_insert_with_key(|top| (capacity(top).unwrap_or_default(), 0));
        // A file is as long as it says, and has a net besides. A folder may be about to grow.
        let most = if about.is_dir() {
            *capacity / 2
        } else {
            *capacity - *capacity / 8
        };
        let left = most.saturating_sub(*taken);
        match size(path, &about, left)? {
            Some(size) => *taken += size,
            None if *taken > 0 => {
                let text = "there is too little room in the Recycle Bin for all of it at once";
                return Err(io::Error::other(text));
            }
            None => {
                let text = "it is too large for the Recycle Bin of its disk";
                return Err(io::Error::other(text));
            }
        }
        Ok(())
    }
}

/// How many bytes the bin of the disk with the highest folder `top` holds at the least.
pub(super) fn capacity(top: &HSTRING) -> Option<u64> {
    let (disk, _) = mounts::space(Path::new(&top.to_os_string()))?;
    let guess = disk / PART_OF_DISK;
    let own = bins::settings(top).and_then(|key| bins::number(bins::OWN, &key, "MaxCapacity"));
    let own = own.map_or(guess, |megabytes| u64::from(megabytes) << 20);
    // Whoever runs the computer can allow less.
    let allowed = bins::rule("RecycleBinSize");
    let allowed = allowed.map_or(own, |percent| disk / 100 * u64::from(percent));
    Some(own.min(allowed))
}

/// The bytes that what is at `path` takes, or `None` as soon as they are more than `most`. A link
/// is one itself. An error when not all can be looked at, or a path in it is too long.
fn size(path: &Path, about: &fs::Metadata, most: u64) -> io::Result<Option<u64>> {
    let blocks = |about: &fs::Metadata| about.len().max(1).next_multiple_of(BLOCK);
    let mut size = blocks(about);
    let whole = wide::whole(path)?;
    let above = whole.as_os_str().len();
    let mut folders = if about.is_dir() {
        vec![whole]
    } else {
        Vec::new()
    };
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            let below = path.as_os_str().len() - above;
            if below + BIN.max(above) >= MAX_PATH as usize {
                let text = "something in it has too long a path for the Recycle Bin";
                return Err(io::Error::other(text));
            }
            let about = entry.metadata()?;
            size = size.saturating_add(blocks(&about));
            if size > most {
                return Ok(None);
            }
            if about.is_dir() {
                folders.push(path);
            }
        }
    }
    Ok((size <= most).then_some(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_measured_with_all_in_it_and_no_further_than_it_has_to_be() {
        let folder = std::env::temp_dir().join(format!("maia-room-{}", std::process::id()));
        fs::create_dir_all(folder.join("in")).unwrap();
        fs::write(folder.join("in/a"), [0; 5000]).unwrap();
        fs::write(folder.join("b"), "").unwrap();
        let measured = |most| size(&folder, &fs::symlink_metadata(&folder).unwrap(), most);
        assert_eq!(measured(1 << 20).unwrap(), Some(5 * BLOCK));
        assert_eq!(measured(5 * BLOCK - 1).unwrap(), None);
        let long = folder.join("n".repeat(200));
        fs::write(wide::whole(&long).unwrap(), "").unwrap();
        assert!(measured(1 << 20).is_err());
        fs::remove_dir_all(wide::whole(&folder).unwrap()).unwrap();
    }
}
