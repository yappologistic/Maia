//! Which disk a path is on, so that jobs on one take turns, and whether it gains from being
//! given several files at once.

use std::path::Path;

use maia_base::folder::Folder;
use maia_base::work::threads;

use crate::place::Place;
use crate::sys::disks as system;

/// The most files copied at once. Past this a solid-state disk and the system's locks on a folder
/// give nothing more.
const MOST_AT_ONCE: usize = 4;

/// A disk by the name that the system gives it, or what stands for a file system that is on none.
pub(crate) type Disk = String;

/// The number of the file system of `path`, or of the nearest folder above it that exists.
pub(crate) fn device_of(path: &Path) -> Option<u64> {
    path.ancestors().find_map(|at| {
        let id = Place::new(at).and_then(|at| Ok(at.look()?.id));
        // The highest folder is in no other.
        let id = id.or_else(|_| Folder::open(at, true)?.id()).ok()?;
        Some(id.disk)
    })
}

/// The disks under `paths`, each once.
pub(crate) fn disks_of<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Disk> {
    let mut disks = system::under(paths);
    disks.sort_unstable();
    disks.dedup();
    disks
}

/// How many files to copy at once on `disks`. A disk that turns is slowed by it, as its head
/// would go back and forth between them.
pub(crate) fn at_once(disks: &[Disk]) -> usize {
    if disks.iter().any(system::turns) {
        1
    } else {
        threads(MOST_AT_ONCE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Fixture;

    #[test]
    fn what_is_yet_to_be_made_is_on_the_disk_of_its_folder() {
        let f = Fixture::new("disk-of");
        let here = disks_of([f.root()]);
        assert_eq!(here.len(), 1);
        assert!(at_once(&here) >= 1);
        let to_be = f.path("not yet/made");
        assert_eq!(disks_of([to_be.as_path(), f.root()]), here);
        assert_eq!(device_of(&to_be), device_of(f.root()));
        assert!(device_of(f.root().ancestors().last().unwrap()).is_some());
        if let Some(far) = &f.far {
            assert_ne!(disks_of([far.as_path()]), here);
            assert_ne!(device_of(far), device_of(f.root()));
        }
    }
}
