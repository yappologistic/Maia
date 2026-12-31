//! The mark that a system gives to what came from the internet, by which it asks the person before
//! a program from there is started. What is taken out of a file that has it came from there too.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::writable;
use crate::sys::{disk, internet};

/// The mark of one file, to be given to others.
#[derive(Debug)]
pub struct Mark(internet::Mark);

/// Whether the system asks the person before it starts the file at `path`, which came from the
/// internet. One whose mark cannot be read is taken for marked.
pub fn is_from_there(path: &Path) -> bool {
    match Mark::of(path) {
        Ok(mark) => mark.is_some(),
        Err(error) => error.kind() != io::ErrorKind::NotFound,
    }
}

impl Mark {
    /// The one that the file at `path` has.
    pub fn of(path: &Path) -> io::Result<Option<Self>> {
        Ok(internet::mark_of(path)?.map(Self))
    }

    /// Gives it to what is at `path`, a folder with all in it. Links stay as they are, and nothing
    /// they lead to gets it. `go_on` is asked before each one. A disk that keeps no such marks is
    /// no error: nothing from the internet has one there.
    pub fn give(&self, path: &Path, go_on: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
        let mut left: Vec<PathBuf> = vec![disk::itself(path)?];
        while let Some(path) = left.pop() {
            go_on()?;
            let about = fs::symlink_metadata(&path)?;
            if about.is_dir() {
                for entry in fs::read_dir(&path)? {
                    left.push(entry?.path());
                }
            }
            if internet::has_marks(&about) {
                self.give_one(&path, &about)?;
            }
        }
        Ok(())
    }

    fn give_one(&self, path: &Path, about: &fs::Metadata) -> io::Result<()> {
        let rights = about.permissions();
        let mut done = self.0.give(path);
        if matches!(&done, Err(error) if error.kind() == io::ErrorKind::PermissionDenied) {
            // Of one that is read only the marks can't be changed either.
            fs::set_permissions(path, writable(&rights))?;
            done = self.0.give(path);
        }
        // Not every disk leaves them alone when it is given a mark.
        if fs::symlink_metadata(path)?.permissions() != rights {
            fs::set_permissions(path, rights)?;
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_in_a_folder_gets_the_mark_of_a_file_and_stays_as_it_is() {
        let folder = maia_testkit::TempFolder::new();
        let at = |name: &str| folder.path().join(name);
        fs::write(at("from.zip"), "zip").unwrap();
        fs::create_dir_all(at("all/below")).unwrap();
        for name in ["all/a.exe", "all/below/fixed.exe", "outside.exe"] {
            fs::write(at(name), "program").unwrap();
        }
        let fixed = at("all/below/fixed.exe");
        let mut rights = fs::metadata(&fixed).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&fixed, rights).unwrap();
        let before = fs::metadata(&fixed).unwrap();
        let has_link = maia_testkit::link(at("outside.exe"), &at("all/link"));
        assert!(!is_from_there(&at("from.zip")) && !is_from_there(&at("nothing")));
        if !maia_testkit::from_the_internet(&at("from.zip")) {
            return;
        }
        let Some(mark) = Mark::of(&at("from.zip")).unwrap() else {
            panic!("it has none");
        };
        mark.give(&at("all"), &|| Ok(())).unwrap();
        let is_marked =
            |name: &str| Mark::of(&at(name)).unwrap().is_some() && is_from_there(&at(name));
        assert!(is_marked("all/a.exe") && is_marked("all/below/fixed.exe"));
        assert!(!has_link || !is_marked("outside.exe"));
        let after = fs::metadata(&fixed).unwrap();
        assert!(after.permissions().readonly());
        assert_eq!(after.modified().unwrap(), before.modified().unwrap());
        assert_eq!(fs::read(at("all/a.exe")).unwrap(), b"program");
        let ends = || Err(io::ErrorKind::Interrupted.into());
        assert!(mark.give(&at("all"), &ends).is_err());
        fs::set_permissions(&fixed, writable(&after.permissions())).unwrap();
    }

    /// As folders from other systems are called, "Smith et al." among them. Asked by its plain path
    /// Windows leaves the dot out, and says that there is no such folder or gives the one beside it.
    #[test]
    fn a_name_that_ends_in_a_dot_keeps_nothing_from_its_mark() {
        let folder = maia_testkit::TempFolder::new();
        let from = folder.path().join("from.zip");
        fs::write(&from, "zip").unwrap();
        let within = folder.path().join("Smith et al.");
        let there = disk::itself(&within).unwrap();
        fs::create_dir(&there).unwrap();
        fs::write(there.join("setup.exe"), "program").unwrap();
        fs::write(there.join("notes."), "text").unwrap();
        let is_marked = maia_testkit::from_the_internet(&from);
        let mark = Mark::of(&from).unwrap();
        assert_eq!(mark.is_some(), is_marked);
        let Some(mark) = mark else { return };
        mark.give(folder.path(), &|| Ok(())).unwrap();
        for name in ["setup.exe", "notes."] {
            assert!(Mark::of(&within.join(name)).unwrap().is_some(), "{name}");
        }
    }
}
