//! Archives in lists: a path below an archive's own is a folder in it.

use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use maia_base::work::Cancel;
use maia_fs::listing::{About, Batch, Builder};
use maia_ops::archive::{Archives, Listing, Lock, is_archive};

use crate::tab::{InArchive, ReadArchive, Trouble};

/// Reads folders in archives with `archives`.
pub fn reader(archives: Archives) -> ReadArchive {
    Arc::new(move |path| read(&archives, path))
}

/// What is in the folder `path` of an archive; `None` when no file on the way there is one.
fn read(archives: &Archives, path: &Path) -> Option<InArchive> {
    let archive = path
        .ancestors()
        .find(|above| is_archive(above) && above.is_file())?;
    let below = path.strip_prefix(archive).ok()?;
    let listing = match archives.list(archive, &Cancel::new()) {
        Ok(listing) => listing,
        Err(error) => {
            return Some(Err(match Lock::of(&error) {
                Some(lock) => Trouble::Locked(archive.into(), lock),
                None => Trouble::Said(maia_base::say::error(&error)),
            }));
        }
    };
    if !listing.is_folder(below) {
        return Some(Err(Trouble::Gone));
    }
    Some(Ok((archive.into(), batch(&listing, below))))
}

fn batch(listing: &Listing, below: &Path) -> Batch {
    let mut builder = Builder::top();
    for item in listing.folder(below) {
        let Some(name) = item.path.file_name() else {
            continue;
        };
        let modified = item
            .modified
            .map(|time| match time.duration_since(UNIX_EPOCH) {
                Ok(since) => i64::try_from(since.as_nanos()).unwrap_or(i64::MAX),
                Err(before) => {
                    i64::try_from(before.duration().as_nanos()).map_or(i64::MIN, |nanos| -nanos)
                }
            });
        let about = About::made_up(item.folder, item.size.unwrap_or_default(), modified);
        builder.item(name.as_bytes(), &about);
    }
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_base::tool::Tools;
    use maia_fs::listing::Listing as Items;
    use std::path::PathBuf;

    /// A tar with `notes/a.txt` and `top.txt`, written by hand.
    fn tar() -> Vec<u8> {
        let mut bytes = Vec::new();
        for name in ["notes/a.txt", "top.txt"] {
            let mut head = [0_u8; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[100..107].copy_from_slice(b"0000644");
            head[124..135].copy_from_slice(b"00000000003");
            head[136..147].copy_from_slice(b"14000000000");
            head[148..156].fill(b' ');
            head[156] = b'0';
            let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
            head[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
            bytes.extend(head);
            let mut body = [0_u8; 512];
            body[..3].copy_from_slice(b"abc");
            bytes.extend(body);
        }
        bytes.extend([0; 1024]);
        bytes
    }

    fn names(root: &Path, batch: Batch) -> Vec<PathBuf> {
        let mut items = Items::new(root);
        items.push(batch);
        (0..items.end()).filter_map(|id| items.path(id)).collect()
    }

    #[test]
    fn a_path_below_an_archive_is_a_folder_in_it() {
        let dir = maia_testkit::TempFolder::new();
        let archive = dir.path().join("old.tar");
        std::fs::write(&archive, tar()).unwrap();
        let archives = Archives::new(Tools::system());

        let (at, batch) = read(&archives, &archive).unwrap().unwrap();
        assert_eq!(at, archive);
        assert_eq!(
            names(&archive, batch),
            [archive.join("notes"), archive.join("top.txt")]
        );
        let below = archive.join("notes");
        let (_, batch) = read(&archives, &below).unwrap().unwrap();
        assert_eq!(names(&below, batch), [below.join("a.txt")]);
    }

    #[test]
    fn what_is_not_in_an_archive_is_gone() {
        let dir = maia_testkit::TempFolder::new();
        let archive = dir.path().join("old.tar");
        std::fs::write(&archive, tar()).unwrap();
        let archives = Archives::new(Tools::system());
        for below in ["none", "top.txt"] {
            let found = read(&archives, &archive.join(below)).unwrap();
            assert_eq!(found.err(), Some(Trouble::Gone), "{below}");
        }
        assert!(read(&archives, &dir.path().join("none")).is_none());
    }
}
