//! Disks that can have no trash. What is replaced there is gone for good, so the person must have
//! been told before.

use std::path::Path;

use maia_base::folder::{About, Id};
use maia_base::paths;

use super::Trash;

/// The disks without a trash that the person was told of, or is to be. Nothing on another is ever
/// deleted because something takes its place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoTrash(Vec<u64>);

impl NoTrash {
    /// Those that something at one of `paths` is on now, which is to be replaced. This looks at the
    /// disk, so it is for a worker.
    pub fn of<'a>(trash: &Trash, paths: impl IntoIterator<Item = &'a Path>) -> Self {
        let mut found = Self::default();
        // The last folder, and its disk where that has none. What lies in one comes together.
        let mut last = (Path::new(""), None);
        for path in paths {
            let Some(folder) = path.parent() else {
                continue;
            };
            if last.0 != folder {
                let is_missing = trash.0.is_missing(&paths::real(folder).unwrap_or_default());
                let disk = is_missing.then(|| About::at(folder).ok()).flatten();
                last = (folder, disk.map(|folder| folder.id.disk));
            }
            if let (_, Some(disk)) = last
                && !found.0.contains(&disk)
                && path.symlink_metadata().is_ok()
            {
                found.0.push(disk);
            }
        }
        found
    }

    /// Whether there is nothing to tell.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Without those in `others`.
    pub(crate) fn leave_out(&mut self, others: &Self) {
        self.0.retain(|disk| !others.0.contains(disk));
    }

    /// Whether the person knows it of the disk that `id` is on.
    pub(crate) fn has(&self, id: Id) -> bool {
        self.0.contains(&id.disk)
    }

    pub(crate) fn join(&mut self, others: Self) {
        self.0.extend(others.0);
    }
}
