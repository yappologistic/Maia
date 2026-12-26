//! A hidden folder for work in progress, beside the place its result goes to, so that the result
//! gets there by a rename. It is gone with all that is left in it when the work is over, whatever
//! came of that and whatever the programs that worked in it left behind, unless somebody's old
//! file ended up in it.

use std::ffi::OsStr;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use maia_base::folder::Names;

use crate::landing::KEPT;
use crate::place::Place;
use crate::remove;

/// How many milliseconds are waited for one that cannot go yet: on some systems whoever looks at
/// new files, as programs against viruses do, keeps them for a moment.
const WAITS: [u64; 5] = [5, 20, 60, 150, 400];

#[derive(Debug)]
pub(crate) struct Stage {
    at: Place,
    inside: Place,
}

impl Stage {
    /// Makes one in the folder of `beside`, for what will be called `name`.
    pub(crate) fn new(beside: &Place, name: &OsStr) -> io::Result<Self> {
        let at = beside.part_for(name);
        at.folder().new_folder(at.name())?;
        let inside = at.enter()?;
        Ok(Self { at, inside })
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.at.path()
    }

    /// Whether its disk takes capital and small letters for the same: then the stage, whose name
    /// has some, is there under another one too.
    pub(crate) fn is_caseless(&self) -> bool {
        let other = self.at.beside(self.at.name().to_ascii_uppercase());
        let number = |at: &Place| at.look().ok().map(|about| about.id);
        number(&other).is_some_and(|there| Some(there) == number(&self.at))
    }

    /// The places in it.
    pub(crate) fn inside(&self) -> &Place {
        &self.inside
    }

    /// The place of `name` in it.
    pub(crate) fn place(&self, name: impl AsRef<OsStr>) -> Place {
        self.inside.beside(name.as_ref())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let mut names = Names::default();
        let _ = names.read(self.inside.folder());
        let is_kept = |at: usize| names.name(at).ends_with(KEPT.as_bytes());
        // An old file that has no other place. Its path was said.
        if !(0..names.len()).any(is_kept) {
            // Closed first: some systems keep a folder that is open.
            self.inside = self.at.clone();
            let is_gone = || remove::ours(&self.at).is_ok() || self.at.look().is_err();
            if !is_gone() {
                WAITS.iter().any(|wait| {
                    std::thread::sleep(Duration::from_millis(*wait));
                    is_gone()
                });
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;

    #[test]
    fn one_that_is_looked_into_goes_a_moment_later() {
        let folder = maia_testkit::TempFolder::new();
        let beside = Place::new(&folder.path().join("a.txt")).unwrap();
        let stage = Stage::new(&beside, "a.txt".as_ref()).unwrap();
        let mut looks = OpenOptions::new();
        looks.write(true).create_new(true).share_mode(0);
        let held = looks.open(stage.path().join("new")).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(60));
                drop(held);
            });
            drop(stage);
        });
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
