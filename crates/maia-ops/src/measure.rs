//! How much there is to do: the bytes and files of what a job was given.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use maia_base::folder::{Folder, Kind, Names};
use maia_base::work::{Cancel, threads};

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
pub fn size_of(paths: &[impl AsRef<Path>], cancel: &Cancel) -> Size {
    let bytes = AtomicU64::new(0);
    let files = AtomicU64::new(0);
    // A folder still to be read: opened when its turn comes, so that few are open at a time.
    let mut first = Vec::new();
    for path in paths.iter().map(AsRef::as_ref) {
        if cancel.is_cancelled() {
            break;
        }
        match path.symlink_metadata() {
            Ok(about) if about.is_dir() => first.push((None, path.as_os_str().to_owned())),
            Ok(about) => {
                bytes.fetch_add(about.len(), Ordering::Relaxed);
                files.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {}
        }
    }
    share(
        threads(8),
        first,
        |(above, name): (Option<Arc<Folder>>, OsString), more| {
            if cancel.is_cancelled() {
                return;
            }
            let opened = match &above {
                Some(folder) => folder.enter(&name),
                None => Folder::open(Path::new(&name), false),
            };
            let Ok(folder) = opened else {
                return;
            };
            let mut names = Names::default();
            // What came before an error counts.
            let _ = names.read(&folder);
            let folder = Arc::new(folder);
            let mut below = Vec::new();
            let mut sum = Size::default();
            for index in 0..names.len() {
                let known = names.what(index) == Kind::Folder;
                let about = (!known).then(|| names.size(&folder, index).ok()).flatten();
                // Some disks do not say what is a folder until asked.
                if known || about.is_some_and(|(_, kind)| kind == Kind::Folder) {
                    below.push((Some(Arc::clone(&folder)), names.os(index).to_owned()));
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
