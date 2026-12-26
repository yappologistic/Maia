//! How much there is to do: the bytes and files of what a job was given.

use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use maia_base::work::{Cancel, threads};
use maia_fs::walk::{Names, open_folder};
use rustix::fs::{AtFlags, CWD, FileType, StatxFlags, statx};

use crate::crew::share;

/// Bytes and files below something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    /// The length of all files together.
    pub bytes: u64,
    /// How many there are: anything that is not a folder.
    pub files: u64,
}

/// Counts what is at each of `paths`, folders with all that is in them. Links count as
/// themselves. What cannot be read is left out: this is for the progress, not for deciding.
pub fn size_of(paths: &[PathBuf], cancel: &Cancel) -> Size {
    let bytes = AtomicU64::new(0);
    let files = AtomicU64::new(0);
    // A folder still to be read: opened when its turn comes, so that few are open at a time.
    let mut first = Vec::new();
    for path in paths {
        if cancel.is_cancelled() {
            break;
        }
        match look(CWD, path.as_os_str()) {
            Some((_, true)) => first.push((None, path.clone())),
            Some((length, false)) => {
                bytes.fetch_add(length, Ordering::Relaxed);
                files.fetch_add(1, Ordering::Relaxed);
            }
            None => {}
        }
    }
    share(
        threads(8),
        first,
        |(above, path): (Option<std::sync::Arc<OwnedFd>>, PathBuf), more| {
            if cancel.is_cancelled() {
                return;
            }
            let opened = match &above {
                Some(folder) => open_folder(folder, &path, false),
                None => open_folder(CWD, &path, false),
            };
            let Ok(folder) = opened else {
                return;
            };
            let mut names = Names::default();
            // What came before an error counts.
            let _ = names.read(&folder);
            let folder = std::sync::Arc::new(folder);
            let mut below = Vec::new();
            let mut sum = Size::default();
            for index in 0..names.len() {
                let name = OsStr::from_bytes(names.name(index));
                let known = names.what(index) == FileType::Directory;
                let about = (!known).then(|| look(&folder, name)).flatten();
                // Some disks do not say what is a folder until asked.
                if known || about.is_some_and(|(_, is_folder)| is_folder) {
                    below.push((
                        Some(std::sync::Arc::clone(&folder)),
                        Path::new(name).to_path_buf(),
                    ));
                } else {
                    sum.bytes += about.map_or(0, |(length, _)| length);
                    sum.files += 1;
                }
            }
            bytes.fetch_add(sum.bytes, Ordering::Relaxed);
            files.fetch_add(sum.files, Ordering::Relaxed);
            if !below.is_empty() {
                more.add(below);
            }
        },
    );
    Size {
        bytes: bytes.into_inner(),
        files: files.into_inner(),
    }
}

/// The length of what is there, and whether it is a folder.
fn look(folder: impl std::os::fd::AsFd, name: &OsStr) -> Option<(u64, bool)> {
    let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    let about = statx(folder, name, flags, StatxFlags::SIZE | StatxFlags::TYPE).ok()?;
    let kind = FileType::from_raw_mode(about.stx_mode.into());
    Some((about.stx_size, kind == FileType::Directory))
}
