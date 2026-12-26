//! The last step of everything that is made: from its hidden name to the one it is meant to have.
//!
//! Nothing that is there is ever written over. A new thing takes a free name in one step that
//! fails when the name is not free, and one that replaces another changes places with it, so the
//! name never leads nowhere, before the old one goes to the trash.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

use maia_base::files::free_name;

use crate::job::Work;
use crate::job::outcome::Note;
use crate::place::{Place, part_name};
use crate::remove;
use crate::trash::{Item, Trash};

/// Names tried when other programs keep taking the one that was free a moment ago.
const TRIES: usize = 100;
/// The end of the hidden name of an old file that could go neither back nor to the trash.
pub(crate) const KEPT: &str = ".maia-kept";

/// Gives what is at `part` the name `name` in `folder`'s folder, or "name (1)" and on when it is
/// taken. Says where it ended up.
pub(crate) fn beside(part: &Place, folder: &Place, name: &OsStr) -> io::Result<Place> {
    // Free most of the time, and moving tells.
    let to = folder.beside(name);
    match part.move_to(&to) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        done => return done.map(|()| to),
    }
    for _ in 0..TRIES {
        let free = free_name(folder.folder_path(), name);
        let free = free.file_name().map_or_else(OsString::new, OsStr::to_owned);
        let to = folder.beside(free);
        match part.move_to(&to) {
            Ok(()) => return Ok(to),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// What became of the one that was replaced.
#[derive(Debug)]
pub(crate) enum Old {
    /// It is in the trash.
    Trashed(Item),
    /// Its disk can have no trash, so it is gone: the person asked for it to be replaced.
    Gone,
    /// It was made from another by the last job, and that one is in the trash.
    Ours,
    /// There was nothing there any more.
    None,
}

/// The same with what goes "over" something, and where it is then: what came with the same job is
/// not what the person wants replaced, and keeps its place. Says so when it does, of `source`.
pub(crate) fn over_older(
    part: &Place,
    target: &Place,
    source: &Path,
    work: &Work<'_>,
) -> io::Result<(Place, Old)> {
    if work.state.is_fresh(&target.path()) {
        let to = beside(part, target, target.name())?;
        work.state.remark(source, Note::Renamed);
        return Ok((to, Old::None));
    }
    replace(part, target, work).map(|old| (target.clone(), old))
}

/// Puts what is at `part` in the place of what is at `target`, for a job, which says so when what
/// was there could not be kept.
pub(crate) fn replace(part: &Place, target: &Place, work: &Work<'_>) -> io::Result<Old> {
    let old = over(part, target, work.trash)?;
    if matches!(old, Old::Gone) {
        work.state.remark(&target.path(), Note::NotKept);
    }
    Ok(old)
}

/// Puts what is at `part` in the place of what is at `target`. When that fails, both are where
/// they were.
pub(crate) fn over(part: &Place, target: &Place, trash: &Trash) -> io::Result<Old> {
    match part.swap_with(target) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound && !target.taken() => {
            return part.move_to(target).map(|()| Old::None);
        }
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            return without_swap(part, target, trash);
        }
        Err(error) => return Err(error),
    }
    // The old one has the hidden name now.
    match trash.put_as(part, Some(&target.path())) {
        Ok(item) => Ok(Old::Trashed(item)),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            remove::ours(part).map(|()| Old::Gone)
        }
        Err(error) => {
            if part.swap_with(target).is_err() {
                return Err(shown(part, target, &error));
            }
            Err(error)
        }
    }
}

/// Gives the old one, which is at `part` and could not go back to `target`, a name that is seen.
/// Whoever made `part` takes what is there away after an error, as an unfinished copy. So where
/// even that name cannot be had, it stays in the folder it is in, under one that nobody clears.
fn shown(part: &Place, target: &Place, error: &io::Error) -> io::Error {
    let error = maia_base::say::error(error);
    let now = beside(part, target, target.name()).map(|now| now.name().to_owned());
    let now = now.unwrap_or_else(|_| {
        let mut name = part_name(target.name());
        name.push(KEPT);
        let kept = part.beside(name);
        let at = part.move_to(&kept).map_or(part, |()| &kept);
        at.path().into_os_string()
    });
    let now = now.to_string_lossy();
    io::Error::other(format!("{error}; the one that was there is now “{now}”"))
}

/// For disks that cannot swap two names in one step: the old one goes first, and comes back if
/// the new one does not make it.
fn without_swap(part: &Place, target: &Place, trash: &Trash) -> io::Result<Old> {
    let old = match trash.put_as(target, None) {
        Ok(item) => Old::Trashed(item),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            return set_aside(part, target).map(|()| Old::Gone);
        }
        Err(error) => return Err(error),
    };
    if let Err(error) = part.move_to(target) {
        if let Old::Trashed(item) = &old {
            trash.restore(item)?;
        }
        return Err(error);
    }
    Ok(old)
}

/// Puts what is at `part` in the place of something of ours at `target`, which nobody will miss.
pub(crate) fn over_ours(part: &Place, target: &Place) -> io::Result<()> {
    match part.swap_with(target) {
        Ok(()) => remove::ours(part),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => set_aside(part, target),
        Err(error) => Err(error),
    }
}

/// Puts what is at `part` in the place of what is at `target`, which is taken away once the new one
/// is there.
fn set_aside(part: &Place, target: &Place) -> io::Result<()> {
    let aside = target.part_for(target.name());
    target.move_to(&aside)?;
    if let Err(error) = part.move_to(target) {
        aside.move_to(target)?;
        return Err(error);
    }
    remove::ours(&aside)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::fixture::Fixture;
    use crate::stage::Stage;

    #[test]
    fn a_taken_name_gets_a_number_and_keeps_its_bytes() {
        let f = Fixture::new("beside");
        f.write("a.txt", "old");
        f.write(".part", "new");
        let part = f.place(".part");
        let to = beside(&part, &part, OsStr::new("a.txt")).unwrap();
        assert_eq!(to.name(), "a (1).txt");
        assert_eq!(
            (f.read("a.txt"), f.read("a (1).txt")),
            ("old".into(), "new".into())
        );
    }

    #[test]
    fn a_replacement_sends_the_old_one_to_the_trash_under_its_own_name() {
        let f = Fixture::new("over");
        for swap in [true, false] {
            f.write("a.txt", "old");
            f.write(".part", "new");
            let (part, target) = (f.place(".part"), f.place("a.txt"));
            let old = if swap {
                over(&part, &target, &f.trash)
            } else {
                without_swap(&part, &target, &f.trash)
            };
            let Ok(Old::Trashed(item)) = old else {
                panic!("{old:?}")
            };
            assert_eq!(item.original, f.path("a.txt"));
            assert_eq!(fs::read_to_string(&item.file).unwrap(), "old");
            assert_eq!(f.read("a.txt"), "new");
            assert!(!f.path(".part").exists());
        }
        assert_eq!(f.trash.list().len(), 2);
    }

    #[test]
    fn an_old_one_that_cannot_go_back_gets_a_name_that_is_seen() {
        let f = Fixture::new("over-shown");
        f.write(".part", "old");
        f.write("a.txt", "new");
        let (part, target) = (f.place(".part"), f.place("a.txt"));
        let error = shown(&part, &target, &io::Error::other("no room"));
        assert_eq!(
            error.to_string(),
            "no room; the one that was there is now “a (1).txt”"
        );
        assert_eq!(f.tree(), ["a (1).txt: old", "a.txt: new"]);
    }

    #[test]
    fn an_old_one_that_can_go_nowhere_is_not_cleared_away() {
        let f = Fixture::new("over-kept");
        f.write("a.txt", "new");
        let target = Place::new(&f.folder("gone").join("a.txt")).unwrap();
        if cfg!(windows) {
            // A folder that is worked in stays there.
            assert!(fs::remove_dir(f.path("gone")).is_err());
            return;
        }
        fs::remove_dir_all(f.path("gone")).unwrap();
        let stage = Stage::new(&f.place("a.txt"), OsStr::new("a.txt")).unwrap();
        let part = stage.place("new");
        fs::write(part.path(), "old").unwrap();
        let said = shown(&part, &target, &io::Error::other("no room")).to_string();
        let kept = said.split(['“', '”']).nth(1).unwrap().to_owned();
        // As whoever made it does after an error.
        assert!(part.unlink().is_err());
        drop(stage);
        assert_eq!(fs::read_to_string(&kept).unwrap(), "old", "{said}");
        // Any other is gone with its folder.
        fs::remove_file(&kept).unwrap();
        fs::remove_dir(Path::new(&kept).parent().unwrap()).unwrap();
        drop(Stage::new(&f.place("a.txt"), OsStr::new("a.txt")).unwrap());
        assert_eq!(f.tree(), ["a.txt: new"]);
    }

    #[test]
    fn a_replacement_that_cannot_be_done_leaves_the_old_one() {
        let f = Fixture::new("over-fails");
        f.write("a.txt", "old");
        // The new one is not there: the swap fails, and so does the way without it.
        let (part, target) = (f.place(".part"), f.place("a.txt"));
        assert!(over(&part, &target, &f.trash).is_err());
        assert_eq!(f.read("a.txt"), "old");
        assert!(without_swap(&part, &target, &f.trash).is_err());
        assert_eq!(f.read("a.txt"), "old", "back from the trash");
        assert_eq!(f.trash.list().len(), 0);
        // The trash is in the way itself: a file where its folder should be.
        let broken = Trash::at(&f.write("not a folder", "x").join("Trash"), &[]);
        f.write(".part", "new");
        assert!(over(&part, &target, &broken).is_err());
        assert_eq!(
            (f.read("a.txt"), f.read(".part")),
            ("old".into(), "new".into())
        );
    }
}
