//! Disks that can have no trash. What is replaced there is gone for good, so the person must have
//! been told before, and only what they were told of goes.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::folder::About;
use maia_base::meant::Meant;
use maia_base::paths;

use super::Trash;
use crate::landing::unkept;
use crate::place::Place;

/// The disks without a trash that the person was told of, or is to be. Nothing on another is ever
/// deleted because something takes its place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoTrash {
    disks: Vec<u64>,
    /// What was there then, by its path. All that is in a folder counts with it, as when two become
    /// one.
    seen: HashMap<PathBuf, Meant>,
}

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
                let is_missing = trash
                    .bins
                    .is_missing(&paths::real(folder).unwrap_or_default());
                let disk = is_missing.then(|| About::at(folder).ok()).flatten();
                last = (folder, disk.map(|folder| folder.id.disk));
            }
            if let (_, Some(disk)) = last
                && path.symlink_metadata().is_ok()
            {
                if !found.disks.contains(&disk) {
                    found.disks.push(disk);
                }
                found.see(path);
            }
        }
        found
    }

    /// The person is asked about what is at `path` as well.
    pub(crate) fn see(&mut self, path: &Path) {
        self.seen
            .insert(path.to_path_buf(), Meant::now(path.to_path_buf()));
    }

    /// Whether there is nothing to tell.
    pub fn is_empty(&self) -> bool {
        self.disks.is_empty()
    }

    /// Without those in `others`.
    pub(crate) fn leave_out(&mut self, others: &Self) {
        self.disks.retain(|disk| !others.disks.contains(disk));
    }

    /// An error unless the person knows that what is at `old`, and was at `target` until a moment
    /// ago, is deleted.
    pub(crate) fn allows(&self, target: &Place, old: &Place) -> io::Result<()> {
        let disk = target.folder().id()?.disk;
        if !self.disks.contains(&disk) {
            return Err(unkept());
        }
        let path = target.path();
        let known = path.ancestors().find_map(|at| self.seen.get(at));
        match known {
            Some(known) if known.path() == path => known.check_at(&old.path()),
            Some(folder) => folder.check(),
            None => Err(unkept()),
        }
    }

    pub(crate) fn join(&mut self, others: Self) {
        self.disks.extend(others.disks);
        self.seen.extend(others.seen);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use maia_base::Wake;
    use maia_base::tool::Tools;

    use super::*;
    use crate::fixture::{Fixture, until};
    use crate::{Answer, Conflict, Engine, Phase, Task, Transfer};

    /// Puts another file where the one called `name` is, whose name it gets.
    fn exchange(f: &Fixture, name: &str) {
        let new = f.write("another", "another");
        fs::rename(new, f.path(name)).unwrap();
    }

    fn engine(f: &Fixture) -> Engine {
        let trash = Trash::missing_at(&f.path("Trash"), &[f.path("disk")]);
        Engine::new(trash, Tools::system(), Wake::none())
    }

    #[test]
    fn what_took_its_place_since_the_person_was_told_stays() {
        let f = Fixture::new("told-of-another");
        let copies = ["a.txt", "b.txt", "new.txt"].map(|name| {
            let from = f.write(&format!("src/{name}"), "new");
            (from, f.path("disk").join(name))
        });
        f.write("disk/a.txt", "old");
        f.write("disk/b.txt", "old");
        let task = Task::Sync {
            copies: copies.to_vec(),
            remove: Vec::new(),
        };
        let told = engine(&f).start(task.clone(), false).wait().unkept;
        exchange(&f, "disk/a.txt");
        exchange(&f, "disk/new.txt");
        let outcome = engine(&f).start_told(task, false, told).wait();
        assert_eq!(outcome.problems.len(), 2, "{:?}", outcome.problems);
        let now = ["a.txt", "b.txt", "new.txt"].map(|name| f.read(&format!("disk/{name}")));
        assert_eq!(now, ["another", "new", "another"]);
    }

    #[test]
    fn an_answer_is_about_what_was_there_when_it_was_asked() {
        let f = Fixture::new("asked-of-another");
        let sources = ["a.txt", "b.txt"].map(|name| {
            f.write(&format!("disk/{name}"), "old");
            f.write(&format!("src/{name}"), "new")
        });
        let transfer = Transfer {
            otherwise: Conflict::Ask,
            ..Transfer::new(sources.to_vec(), f.path("disk"))
        };
        let job = engine(&f).start(Task::Copy(transfer), false);
        until("the question", || {
            matches!(job.progress().phase, Phase::Asking(_))
        });
        exchange(&f, "disk/b.txt");
        job.answer(Answer {
            conflict: Conflict::Replace,
            for_all: true,
        });
        let outcome = job.wait();
        assert_eq!(outcome.problems.len(), 1, "{:?}", outcome.problems);
        assert_eq!(
            (f.read("disk/a.txt"), f.read("disk/b.txt")),
            ("new".into(), "another".into())
        );
    }

    #[test]
    fn what_is_in_a_folder_goes_with_the_answer_about_it() {
        let f = Fixture::new("asked-of-a-folder");
        f.write("src/box/in/c.txt", "new");
        f.write("disk/box/in/c.txt", "old");
        let transfer = Transfer {
            otherwise: Conflict::Ask,
            ..Transfer::new(vec![f.path("src/box")], f.path("disk"))
        };
        let job = engine(&f).start(Task::Copy(transfer), false);
        until("the question", || {
            matches!(job.progress().phase, Phase::Asking(_))
        });
        job.answer(Answer {
            conflict: Conflict::Merge,
            for_all: false,
        });
        let outcome = job.wait();
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.read("disk/box/in/c.txt"), "new");
    }
}
