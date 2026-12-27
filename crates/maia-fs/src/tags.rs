//! Tags and colour labels, kept on the files themselves, so they travel with the files. Where the
//! system or its file managers have tags they are the same ones. A colour label is a tag named
//! after one of seven colours.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use maia_base::Wake;
use maia_base::work::{Cancel, lock};

use crate::learn::Learned;
use crate::sys::notes;
use crate::walk::{Folder, Options, walk};

/// The colour labels, in the order they are offered.
pub const LABELS: [&str; 7] = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"];

/// The place of a colour label among [`LABELS`], in any case; `None` for a tag that is a word.
pub fn label(tag: &str) -> Option<usize> {
    LABELS
        .iter()
        .position(|label| label.eq_ignore_ascii_case(tag))
}

/// "Red,work, taxes" as tags in their order, without blanks or repeats.
pub fn parse(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in text.split(',').map(str::trim).filter(|tag| !tag.is_empty()) {
        if !tags.iter().any(|known| known == tag) {
            tags.push(tag.to_owned());
        }
    }
    tags
}

/// A file's tags; none when it has none, its disk can't keep any or they can't be read.
pub fn read(path: &Path) -> Vec<String> {
    notes::tags(path).unwrap_or_default()
}

/// Gives the file exactly these tags.
pub fn write(path: &Path, tags: &[String]) -> io::Result<()> {
    notes::set_tags(path, tags)
}

/// Gives the file the tags `to` in place of `from`. An error when it has others now, or some that
/// can't be read.
pub fn exchange(path: &Path, from: &[String], to: &[String]) -> io::Result<()> {
    if notes::tags(path)? != from {
        return Err(io::Error::other("its tags changed since"));
    }
    write(path, to)
}

/// A key that orders tags: colour labels in their order, then words from A to Z.
fn place(tag: &str) -> (usize, String) {
    (label(tag).unwrap_or(LABELS.len()), tag.to_lowercase())
}

/// The tag a file is sorted and grouped by.
pub fn leading(tags: &[String]) -> Option<&String> {
    tags.iter().min_by_key(|tag| place(tag))
}

/// `tags` in the order they are listed.
pub fn ordered(tags: &[String]) -> Vec<String> {
    let mut tags = tags.to_vec();
    tags.sort_by_cached_key(|tag| place(tag));
    tags
}

/// A change to a file's tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Has the file have this one.
    Add(String),
    /// Has it not have this one.
    Remove(String),
    /// Has it have the second instead of the first.
    Rename(String, String),
}

impl Edit {
    /// What `tags` become. Case does not tell tags apart.
    pub fn apply(&self, tags: &[String]) -> Vec<String> {
        let mut tags = tags.to_vec();
        match self {
            Self::Add(tag) => {
                if !tags.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
                    tags.push(tag.clone());
                }
                tags
            }
            Self::Remove(tag) => {
                tags.retain(|known| !known.eq_ignore_ascii_case(tag));
                tags
            }
            Self::Rename(from, to) => {
                for tag in tags.iter_mut().filter(|tag| tag.eq_ignore_ascii_case(from)) {
                    tag.clone_from(to);
                }
                parse(&tags.join(","))
            }
        }
    }
}

/// A file's tags before and after a change, for undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The file.
    pub path: PathBuf,
    /// What it had.
    pub before: Vec<String>,
    /// What it was given.
    pub after: Vec<String>,
}

/// What came of changing many files.
#[derive(Debug, Default)]
pub struct Outcome {
    /// The changes made.
    pub changes: Vec<Change>,
    /// Files that could not be changed, and why.
    pub failed: Vec<(PathBuf, String)>,
}

/// The tags of files, as far as they were read.
#[derive(Debug)]
pub struct Tags(Learned<Vec<String>>);

impl Tags {
    /// Nothing read yet. `wake` is called as more is.
    pub fn new(wake: Wake) -> Self {
        let some = |path: &Path| Some(read(path)).filter(|tags| !tags.is_empty());
        Self(Learned::new("tags", some, wake))
    }

    /// The cache, to ask about a file.
    pub fn of(&self, path: &Path) -> Option<Vec<String>> {
        self.0
            .ask(path)
            .map(|tags| tags.map(|tags| tags.to_vec()).unwrap_or_default())
    }

    /// Whether the file has `tag`; `false` while its tags are being read.
    pub fn has(&self, path: &Path, tag: &str) -> bool {
        let tags = self.0.ask(path).flatten();
        tags.is_some_and(|tags| tags.iter().any(|known| known.eq_ignore_ascii_case(tag)))
    }

    /// The tag the file is sorted by.
    pub fn leading(&self, path: &Path) -> Option<String> {
        leading(&self.0.ask(path).flatten()?).cloned()
    }

    /// Changes when more is known.
    pub fn generation(&self) -> u64 {
        self.0.generation()
    }

    /// These tags were read off the file.
    pub fn learn(&self, path: &Path, tags: Vec<String>) {
        self.0
            .learn(path, Some(tags).filter(|tags| !tags.is_empty()));
    }

    /// The file changed on the disk.
    pub fn forget(&self, path: &Path) {
        self.0.forget(path);
    }

    /// Every tag met so far, as listed.
    pub fn known(&self) -> Vec<String> {
        let mut known = Vec::new();
        self.0.each(|_, tags| known.extend(tags.iter().cloned()));
        known.sort_by_cached_key(|tag| place(tag));
        known.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        known
    }

    fn store(&self, path: &Path, tags: &[String]) -> io::Result<()> {
        write(path, tags)?;
        self.0
            .learn(path, Some(tags.to_vec()).filter(|tags| !tags.is_empty()));
        Ok(())
    }

    /// Changes the tags of files. Reads and writes them: for a worker.
    pub fn edit(&self, paths: &[PathBuf], edit: &Edit) -> Outcome {
        let mut outcome = Outcome::default();
        for path in paths {
            match self.edit_one(path, edit) {
                Ok(change) => outcome.changes.extend(change),
                Err(error) => outcome
                    .failed
                    .push((path.clone(), maia_base::say::error(&error))),
            }
        }
        outcome
    }

    /// `None` when the file has these tags already. Tags that can't be read are never written over.
    fn edit_one(&self, path: &Path, edit: &Edit) -> io::Result<Option<Change>> {
        let before = notes::tags(path)?;
        let after = edit.apply(&before);
        if before == after {
            return Ok(None);
        }
        self.store(path, &after)?;
        Ok(Some(Change {
            path: path.to_path_buf(),
            before,
            after,
        }))
    }

    /// Every file below `root` that has `tag`. `enter` says which folders to look into. For a
    /// worker.
    pub fn search(
        &self,
        root: &Path,
        tag: &str,
        enter: &(dyn Fn(&Folder<'_>, usize) -> bool + Sync),
        cancel: &Cancel,
    ) -> Vec<PathBuf> {
        let options = Options {
            hidden: false,
            other_disks: false,
            threads: 0,
        };
        let found = Mutex::new(Vec::new());
        // A root that can't be read has nothing to find.
        let _ = walk(root, &options, cancel, (), |folder, (), (): &mut ()| {
            for index in 0..folder.names.len() {
                if !enter(folder, index) {
                    folder.skip(index);
                    continue;
                }
                if folder.names.hidden(index) {
                    continue;
                }
                let path = folder.path.join(folder.names.os(index));
                let tags = read(&path);
                if tags.is_empty() {
                    continue;
                }
                if tags.iter().any(|known| known.eq_ignore_ascii_case(tag)) {
                    lock(&found).push(path.clone());
                }
                self.0.learn(&path, Some(tags));
            }
        });
        let mut found = found
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        found.sort();
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(all: &[&str]) -> Vec<String> {
        all.iter().map(|&tag| tag.to_owned()).collect()
    }

    #[test]
    fn labels_come_before_words() {
        assert_eq!(
            parse(" Red,work,, Red ,taxes"),
            tags(&["Red", "work", "taxes"])
        );
        let mixed = tags(&["work", "blue", "Attic", "Red"]);
        assert_eq!(ordered(&mixed), tags(&["Red", "blue", "Attic", "work"]));
        assert_eq!(leading(&mixed).unwrap(), "Red");
        assert_eq!(leading(&[]), None);
    }

    #[test]
    fn edits_ignore_case_and_make_no_repeats() {
        let had = tags(&["Work", "red"]);
        assert_eq!(Edit::Add("work".into()).apply(&had), had);
        assert_eq!(Edit::Remove("RED".into()).apply(&had), tags(&["Work"]));
        assert_eq!(
            Edit::Rename("work".into(), "red".into()).apply(&had),
            tags(&["red"])
        );
    }

    #[test]
    fn they_live_on_the_file_and_changes_can_be_taken_back() {
        let room = maia_testkit::TempFolder::new();
        let folder = room.path().to_path_buf();
        std::fs::create_dir_all(folder.join("below")).unwrap();
        let file = folder.join("below/a");
        std::fs::write(&file, "").unwrap();
        let kept = write(&file, &tags(&["probe"]));
        if !maia_testkit::has(maia_testkit::TAGS, kept.is_ok()) {
            return;
        }
        write(&file, &[]).unwrap();
        write(&file, &[]).unwrap();
        let store = Tags::new(Wake::none());
        let made = store.edit(std::slice::from_ref(&file), &Edit::Add("work".into()));
        assert_eq!((made.changes.len(), read(&file)), (1, tags(&["work"])));
        assert_eq!(store.of(&file), Some(tags(&["work"])));
        let everywhere = |_: &Folder<'_>, _| true;
        assert_eq!(
            store.search(&folder, "WORK", &everywhere, &Cancel::new()),
            std::slice::from_ref(&file)
        );
        exchange(&file, &tags(&["work"]), &tags(&["other"])).unwrap();
        exchange(&file, &tags(&["work"]), &[]).unwrap_err();
        assert_eq!(read(&file), tags(&["other"]));
        // Some disks keep no more than some thousand bytes. Whatever is there stays.
        let many: Vec<String> = (0..1_000).map(|n| format!("tag {n}")).collect();
        let _ = write(&file, &many);
        let mut had = read(&file);
        assert!(had == many || had == ["other"], "{had:?}");
        let made = store.edit(std::slice::from_ref(&file), &Edit::Remove(had[0].clone()));
        assert_eq!(made.changes.len(), 1);
        had.remove(0);
        assert_eq!(read(&file), had);
    }
}
