//! What is chosen in a tab, added up once and not for every picture: of a million files that took
//! longer than a picture may.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use maia_fs::marks::Marks;

use super::Tab;

/// The sum of what is chosen.
#[derive(Debug, PartialEq, Eq)]
pub struct Added {
    of: Of,
    /// The files that are not in a folder which is chosen too, in bytes.
    pub files: u64,
    /// The folders that are in no other; `None` when there are more than was asked for.
    pub folders: Option<Vec<PathBuf>>,
}

/// What it was worked out for. While that is the same, so is the sum.
#[derive(Debug, PartialEq, Eq)]
struct Of {
    marks: Marks,
    version: u64,
    reads: u64,
    is_tree: bool,
    most: usize,
}

/// The sum that was worked out last.
#[derive(Clone, Debug, Default)]
pub(super) struct Last(RefCell<Option<Rc<Added>>>);

impl Tab {
    /// The sum of what is chosen, with no more folders than `most`.
    pub fn added(&self, most: usize) -> Rc<Added> {
        let mut last = self.choice.added.0.borrow_mut();
        let holds = |last: &Rc<Added>| {
            let of = &last.of;
            (of.version, of.reads) == (self.version, self.reads)
                && (of.is_tree, of.most) == (!self.open.is_empty(), most)
                && of.marks == self.choice.marks
        };
        if let Some(last) = last.as_ref().filter(|last| holds(last)) {
            return Rc::clone(last);
        }
        let new = Rc::new(self.add(most));
        *last = Some(Rc::clone(&new));
        new
    }

    fn add(&self, most: usize) -> Added {
        let marks = &self.choice.marks;
        let is_tree = !self.open.is_empty();
        let (mut folders, mut files) = (Vec::new(), Vec::new());
        let mut size = 0;
        for id in marks.iter() {
            match self.item(id) {
                Some(item) if item.is_folder() => folders.push(id),
                Some(_) if is_tree => files.push(id),
                Some(item) => size += item.size(),
                None => {}
            }
        }
        let is_few = folders.len() <= most;
        let folders: Option<HashSet<PathBuf>> = is_few.then(|| {
            let paths = folders.into_iter().filter_map(|id| self.path_of(id));
            paths.collect()
        });
        // In a tree a file can be chosen with the folder that it is in, and counts once.
        let within = |path: &Path| {
            let folders = folders.as_ref().filter(|it| !it.is_empty());
            folders.is_some_and(|it| path.ancestors().skip(1).any(|above| it.contains(above)))
        };
        for id in files {
            if !self.path_of(id).is_some_and(|path| within(&path)) {
                size += self.item(id).map_or(0, |item| item.size());
            }
        }
        let tops = folders
            .as_ref()
            .map(|all| all.iter().filter(|path| !within(path)).cloned().collect());
        Added {
            of: Of {
                marks: marks.clone(),
                version: self.version,
                reads: self.reads,
                is_tree,
                most,
            },
            files: size,
            folders: tops,
        }
    }
}
