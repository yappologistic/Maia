//! The last step of everything that is made: from its hidden name to the one it is meant to have.
//!
//! Nothing that is there is ever written over. A new thing takes a free name in one step that
//! fails when the name is not free, and one that replaces another changes places with it, so the
//! name never leads nowhere, before the old one goes to the trash.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

use maia_base::files::free_name;
use maia_base::folder::About;
use maia_base::names;
use maia_base::{say, the_bin};

use crate::job::Work;
use crate::job::outcome::Note;
use crate::place::Place;
use crate::remove;
use crate::trash::{Item, NoTrash, Trash};

/// Names tried when other programs keep taking the one that was free a moment ago.
const TRIES: usize = 100;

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
    /// Its disk can have no trash, so it is gone, as the person was told.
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
    let old = over(part, target, work.trash, &work.state.told())?;
    if matches!(old, Old::Gone) {
        work.state.remark(&target.path(), Note::NotKept);
    }
    Ok(old)
}

/// Puts what is at `part` in the place of what is at `target`. When that fails, both are where
/// they were. What was there is deleted only where the person was `told` that there is no trash.
pub(crate) fn over(part: &Place, target: &Place, trash: &Trash, told: &NoTrash) -> io::Result<Old> {
    match part.swap_with(target) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound && !target.taken() => {
            return part.move_to(target).map(|()| Old::None);
        }
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            return without_swap(part, target, trash, told);
        }
        Err(error) => return Err(error),
    }
    // The old one has the hidden name now.
    match trash.put_as(part, Some(&target.path())) {
        Ok(item) => Ok(Old::Trashed(item)),
        Err(error) => {
            let Some(error) = stays(error, target, part, told) else {
                return remove::ours(part).map(|()| Old::Gone);
            };
            if part.swap_with(target).is_err() {
                return Err(shown(part, target, &error));
            }
            Err(error)
        }
    }
}

/// Why the old one, which is at `old` and was at `target`, stays after `error` of the trash. Nothing
/// when the person knows that it is deleted instead.
fn stays(error: io::Error, target: &Place, old: &Place, told: &NoTrash) -> Option<io::Error> {
    if error.kind() == io::ErrorKind::Unsupported {
        return told.allows(target, old).err();
    }
    Some(error)
}

/// Said of what is not replaced, as the person did not know that it would be deleted.
pub(crate) fn unkept() -> io::Error {
    io::Error::other(concat!(
        "it was not replaced, as ",
        the_bin!(),
        " takes nothing from its disk"
    ))
}

/// Gives what waits at `hidden` its name `to` back after `error`, and says so when somebody has
/// that by now.
pub(crate) fn back(hidden: &Place, to: &Place, error: io::Error) -> io::Error {
    match hidden.move_to(to) {
        Ok(()) => error,
        Err(_) => shown(hidden, to, &error),
    }
}

/// Gives the old one, which is at `hidden` and could not go back to `target`, a name that is seen.
/// Whoever made `hidden` takes what is there away after an error, as an unfinished copy. So where
/// even that name cannot be had, it stays where it is and is spared.
fn shown(hidden: &Place, target: &Place, error: &io::Error) -> io::Error {
    let error = say::error(error);
    if !hidden.taken() {
        // It did go away, and the error says where to look for it.
        return io::Error::other(error);
    }
    let now = if let Ok(now) = beside(hidden, target, target.name()) {
        now.name().to_owned()
    } else {
        remove::spare(hidden);
        hidden.path().into_os_string()
    };
    let (old, now) = (names::shown(target.name()), names::shown(now));
    io::Error::other(format!("{error}; the old “{old}” is now “{now}”"))
}

/// For disks that cannot swap two names in one step: the old one goes first, and comes back if
/// the new one does not make it.
fn without_swap(part: &Place, target: &Place, trash: &Trash, told: &NoTrash) -> io::Result<Old> {
    let item = match trash.put_as(target, None) {
        Ok(item) => item,
        Err(error) => {
            if let Some(error) = stays(error, target, target, told) {
                return Err(error);
            }
            let old = change_places(part, target)?;
            return remove::ours(&old).map(|()| Old::Gone);
        }
    };
    if let Err(error) = part.move_to(target) {
        if trash.restore(&item).is_err() {
            let (error, old) = (say::error(&error), names::shown(target.name()));
            let error = format!(concat!("{}; the old “{}” is in ", the_bin!()), error, old);
            return Err(io::Error::other(error));
        }
        return Err(error);
    }
    Ok(Old::Trashed(item))
}

/// Puts what is at `part` in the place of what is at `target` and was made by us a moment ago.
/// Nobody will miss that, but what somebody made of it since goes to the trash: `is_ours` looks at
/// it once more when nobody finds it under its name any longer.
pub(crate) fn over_ours(
    part: &Place,
    target: &Place,
    trash: &Trash,
    is_ours: impl Fn(&About) -> bool,
) -> io::Result<Old> {
    let old = change_places(part, target)?;
    if old.look().is_ok_and(|about| is_ours(&about)) {
        return remove::ours(&old).map(|()| Old::Ours);
    }
    let put = trash.put_as(&old, Some(&target.path()));
    put.map(Old::Trashed)
        .map_err(|error| shown(&old, target, &error))
}

/// Has what is at `part` and at `target` change places, and says where the old one is.
fn change_places(part: &Place, target: &Place) -> io::Result<Place> {
    match part.swap_with(target) {
        Ok(()) => return Ok(part.clone()),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
        Err(error) => return Err(error),
    }
    one_after_the_other(part, target)
}

/// The same in two steps. The old one may be deleted next, so where a disk can be asked to have the
/// new one by its name before a rename ends, as on Windows, it is.
fn one_after_the_other(part: &Place, target: &Place) -> io::Result<Place> {
    let (part, target) = (&part.clone().settled(), &target.clone().settled());
    let aside = target.part_for(target.name());
    target.move_to(&aside)?;
    match part.move_to(target) {
        Ok(()) => Ok(aside),
        Err(error) => Err(back(&aside, target, error)),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::fixture::Fixture;
    use crate::place::tests::was_settled;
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
                over(&part, &target, &f.trash, &NoTrash::default())
            } else {
                without_swap(&part, &target, &f.trash, &NoTrash::default())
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
            "no room; the old “a.txt” is now “a (1).txt”"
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
        let kept = part.path();
        assert!(said.contains(kept.to_str().unwrap()), "{said}");
        // As whoever made it does after an error.
        assert!(remove::ours(&part).is_err());
        drop(stage);
        assert_eq!(fs::read_to_string(&kept).unwrap(), "old");
        // Any other is gone with its folder.
        fs::remove_dir_all(kept.parent().unwrap()).unwrap();
        drop(Stage::new(&f.place("a.txt"), OsStr::new("a.txt")).unwrap());
        assert_eq!(f.tree(), ["a.txt: new"]);
    }

    #[test]
    fn what_somebody_made_of_ours_since_is_not_lost() {
        let f = Fixture::new("over-ours");
        for (is_ours, trashed) in [(true, 0), (false, 1)] {
            f.write("a.txt", "old");
            f.write(".part", "new");
            let (part, target) = (f.place(".part"), f.place("a.txt"));
            over_ours(&part, &target, &f.trash, |_| is_ours).unwrap();
            assert_eq!(f.tree(), ["a.txt: new"]);
            let trash = f.trash.list();
            assert_eq!(trash.len(), trashed);
            for item in trash {
                assert_eq!(item.original, target.path());
                assert_eq!(fs::read_to_string(item.file).unwrap(), "old");
            }
        }
    }

    /// Where there is no trash, or the old one was ours, nothing else has what is in it.
    #[test]
    fn the_new_one_is_on_the_disk_by_its_name_before_the_old_one_goes() {
        let f = Fixture::new("over-settled");
        f.write("a.txt", "old");
        f.write(".part", "new");
        let old = one_after_the_other(&f.place(".part"), &f.place("a.txt")).unwrap();
        assert_eq!(fs::read_to_string(old.path()).unwrap(), "old");
        assert_eq!(f.read("a.txt"), "new");
        assert!(was_settled(&f.path("a.txt")) && was_settled(&old.path()));
    }

    #[test]
    fn one_that_went_aside_comes_back_under_its_name_or_beside_it() {
        let f = Fixture::new("over-back");
        let failed = || io::Error::other("no room");
        for (name, said) in [
            ("a.txt", "no room"),
            ("a (1).txt", "no room; the old “a.txt” is now “a (1).txt”"),
        ] {
            f.write(".aside", "old");
            let error = back(&f.place(".aside"), &f.place("a.txt"), failed());
            assert_eq!(
                (error.to_string(), f.read(name)),
                (said.into(), "old".into())
            );
        }
    }

    #[test]
    fn a_replacement_that_cannot_be_done_leaves_the_old_one() {
        let f = Fixture::new("over-fails");
        f.write("a.txt", "old");
        // The new one is not there: the swap fails, and so does the way without it.
        let (part, target) = (f.place(".part"), f.place("a.txt"));
        assert!(over(&part, &target, &f.trash, &NoTrash::default()).is_err());
        assert_eq!(f.read("a.txt"), "old");
        assert!(without_swap(&part, &target, &f.trash, &NoTrash::default()).is_err());
        assert_eq!(f.read("a.txt"), "old", "back from the trash");
        assert_eq!(f.trash.list().len(), 0);
        // The trash is in the way itself: a file where its folder should be.
        let broken = Trash::at(&f.write("not a folder", "x").join("Trash"), &[]);
        f.write(".part", "new");
        assert!(over(&part, &target, &broken, &NoTrash::default()).is_err());
        assert_eq!(
            (f.read("a.txt"), f.read(".part")),
            ("old".into(), "new".into())
        );
    }
}
