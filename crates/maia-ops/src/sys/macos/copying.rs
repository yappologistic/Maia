//! What only the system here does for a copy: files that share their bytes.

use std::fs::{File, FileTimes};
use std::io;
use std::os::fd::BorrowedFd;
use std::os::macos::fs::FileTimesExt;
use std::time::SystemTime;

use maia_base::folder::About;
use rustix::fs::{CloneFlags, fclonefileat, fstat};
use rustix::io::Errno;

pub(crate) use super::super::unix::copying::{Ways, file, finish_folder};
use crate::copy::Order;

/// Makes the file that is to be the copy. With `share`, true when it has all the bytes of the
/// other already, as both have the same place on the disk.
pub(crate) fn begin(order: &Order<'_>, share: bool) -> io::Result<(File, bool)> {
    let to = order.to;
    if share && !order.about.is_away && !is_locked(order.source) {
        match fclonefileat(order.source, to.folder, to.name, CloneFlags::NOFOLLOW) {
            Ok(()) => return Ok((to.folder.file(to.name)?, true)),
            Err(Errno::EXIST) => return Err(Errno::EXIST.into()),
            // This file may be the odd one.
            Err(Errno::INVAL | Errno::PERM | Errno::ACCESS | Errno::BUSY) => {}
            Err(_) => order.ways.never_share(),
        }
    }
    Ok((to.folder.new_private_file(to.name)?, false))
}

/// Whether the file is locked against every change. The other would be as well, and could not
/// get its name.
fn is_locked(file: &File) -> bool {
    // Immutable or only to be added to, for the person as for the system.
    const LOCKS: u32 = 0x2 | 0x4 | 0x2_0000 | 0x4_0000;
    fstat(file).is_ok_and(|about| about.st_flags & LOCKS != 0)
}

/// Whether a file that takes less room than it is long has holes in it, which the system then finds.
/// Of one that it keeps squeezed, as those of applications often are, what it says of holes is about
/// the bytes on the disk, where such a file has none.
pub(crate) fn can_have_holes(file: &File) -> bool {
    // `UF_COMPRESSED`
    const SQUEEZED: u32 = 0x20;
    fstat(file).is_ok_and(|about| about.st_flags & SQUEEZED == 0)
}

/// Gives a copy the day on which the original was made, as the Finder does: of a photo that is when
/// it was taken. It comes after the other dates, for one that is older takes this one along.
pub(crate) fn made_when(copy: BorrowedFd<'_>, about: &About) {
    // A disk that keeps no such day gives the first one there is.
    let made = about.created.filter(|&made| made > SystemTime::UNIX_EPOCH);
    if let (Some(made), Ok(copy)) = (made, copy.try_clone_to_owned()) {
        // Another disk may have no room for it, as for the other dates.
        let _ = File::from(copy).set_times(FileTimes::new().set_created(made));
    }
}

/// There is no copying inside the kernel but the sharing above.
pub(crate) fn range(_: &File, _: &File, _: u64, _: usize) -> rustix::io::Result<usize> {
    Err(Errno::NOSYS)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use maia_base::tool::Tools;

    use super::*;
    use crate::copy::tests::{copy_one, state};
    use crate::copy::{Copier, Piece, Purpose};
    use crate::fixture::Fixture;
    use crate::job::Task;
    use crate::transfer::Transfer;

    /// As Documents, Pictures and others are in every home folder.
    #[test]
    fn a_folder_that_nobody_may_delete_is_copied_and_the_copy_taken_back() {
        let f = Fixture::new("ban");
        f.write("Documents/letter.txt", "dear");
        f.folder("to");
        let chmod = |word: &[&str]| {
            let tool = Tools::system().tool("chmod").unwrap();
            let answer = tool.args(word).arg(f.path("Documents")).run().unwrap();
            assert!(answer.ok(), "{}", answer.complaint);
        };
        chmod(&["+a", "group:everyone deny delete"]);
        let mut stack = crate::undo::Stack::default();
        let transfer = Transfer::new(vec![f.path("Documents")], f.path("to"));
        let outcome = f.run(Task::Copy(transfer));
        chmod(&["-N"]);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        assert_eq!(f.read("to/Documents/letter.txt"), "dear");
        stack.record(outcome.record.unwrap());
        assert!(f.undo(&mut stack).is_ok());
        let left = ["Documents/", "Documents/letter.txt: dear", "to/"];
        assert_eq!(f.tree(), left);
    }

    /// Applications from the store and from installers are full of such files.
    #[test]
    fn a_file_that_the_system_keeps_squeezed_is_copied_whole() {
        let f = Fixture::new("squeezed");
        let lines = (0..200_000).map(|number| format!("line {number}\n"));
        let text: String = lines.collect();
        let plain = f.write("plain", &text);
        let ditto = Tools::system().tool("ditto").unwrap();
        let ditto = ditto.arg("--hfsCompression").arg(plain);
        let answer = ditto.arg(f.path("squeezed")).run().unwrap();
        assert!(answer.ok(), "{}", answer.complaint);
        let source = File::open(f.path("squeezed")).unwrap();
        assert!(!can_have_holes(&source), "nothing to test with");
        assert!(About::of(&source).unwrap().used < text.len() as u64);
        for check in [false, true] {
            let name = format!("copy {check}");
            let state = state();
            let copier = Copier::new(&state, Purpose::Move, check, 1);
            copier.never_share();
            let piece = Piece {
                from: f.place("squeezed"),
                what: None,
                to: f.place(&name),
                merge: false,
            };
            copier.copy(&piece).unwrap();
            assert!(f.read(&name) == text, "{name}");
        }
    }

    #[test]
    fn a_copy_was_made_when_the_original_was() {
        let f = Fixture::new("made-when");
        let (photo, album) = (f.write("album/photo.jpg", "x"), f.path("album"));
        let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        // One is older than its last change, the other came from elsewhere with an older one.
        for (path, made, changed) in [
            (&photo, 1_000_000_000, 1_100_000_000),
            (&album, 1_200_000_000, 1_100_000_000),
        ] {
            let times = FileTimes::new().set_modified(at(changed));
            let file = File::open(path).unwrap();
            file.set_times(times).unwrap();
            file.set_times(FileTimes::new().set_created(at(made)))
                .unwrap();
        }
        let days = |path: &std::path::Path| {
            let about = fs::metadata(path).unwrap();
            (about.created().unwrap(), about.modified().unwrap())
        };
        copy_one(&f, "album", "same disk", Purpose::Copy).unwrap();
        let mut copies = vec![f.path("same disk")];
        if let Some(far) = f.other_disk() {
            let transfer = Transfer::new(vec![album.clone()], far.clone());
            assert!(f.run(Task::Copy(transfer)).is_ok());
            copies.push(far.join("album"));
        }
        for copy in copies {
            assert_eq!(days(&copy), days(&album), "{}", copy.display());
            assert_eq!(days(&copy.join("photo.jpg")), days(&photo));
        }
    }
}
