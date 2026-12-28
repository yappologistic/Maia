//! What only the system here does for a copy: files that share their bytes.

use std::fs::File;
use std::io;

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

/// There is no copying inside the kernel but the sharing above.
pub(crate) fn range(_: &File, _: &File, _: u64, _: usize) -> rustix::io::Result<usize> {
    Err(Errno::NOSYS)
}

#[cfg(test)]
mod tests {
    use maia_base::tool::Tools;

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
}
