//! One file into another by the system's own copy, which takes the other streams and the marks of
//! a file along, and on a disk that can lets both share their bytes.

use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::io;

use maia_base::files::read_at;
use maia_base::folder::{About, Folder};

use crate::copy::{Order, Purpose};

/// The system finds the quickest way for each file itself.
#[derive(Debug, Default)]
pub(crate) struct Ways {}

impl Ways {
    /// Nor does it say which it took.
    #[expect(clippy::unused_self, reason = "elsewhere there is a way to leave out")]
    pub(crate) fn never_share(&self) {}
}

/// Read at a time.
const CHUNK: usize = 256 << 10;

/// Copies one file. Whatever goes wrong, nothing is left of what was made.
pub(crate) fn file(order: &Order<'_>) -> io::Result<Option<u64>> {
    let (to, source, about, state) = (order.to, order.source, order.about, order.state);
    let Ways {} = order.ways;
    let mut hashing = order.keys.map(|keys| Hashing {
        hash: keys.build_hasher(),
        room: vec![0; CHUNK],
    });
    let mut counted = 0;
    to.folder.copy_file(source, to.name, &mut |done| {
        state.check()?;
        if let Some(hashing) = &mut hashing {
            // It is in memory still, as it was copied a moment ago.
            hashing.read(source, counted, done)?;
        }
        state.add_bytes(done.saturating_sub(counted));
        counted = counted.max(done);
        Ok(())
    })?;
    let moved = order.purpose == Purpose::Move;
    let is_all = if counted < about.size {
        // It is told of each step, and not in so many words that the last one was the end.
        let there = to.folder.size(to.name);
        there.and_then(|(there, _)| order.is_all(there))
    } else {
        Ok(())
    };
    let finished = is_all.and_then(|()| {
        to.folder
            .finish_file(to.name, (source, about), moved, order.settle)
    });
    if let Err(error) = finished {
        // A file that may never reach the disk looks like one that did.
        let _ = to.folder.remove_file(to.name);
        return Err(error);
    }
    Ok(hashing.map(|hashing| hashing.hash.finish()))
}

/// The hash of what was copied so far.
struct Hashing<H> {
    hash: H,
    room: Vec<u8>,
}

impl<H: Hasher> Hashing<H> {
    /// Adds the bytes `from..to` of `file`.
    fn read(&mut self, file: &File, mut from: u64, to: u64) -> io::Result<()> {
        while from < to {
            let most = usize::try_from(to - from).unwrap_or(CHUNK).min(CHUNK);
            let room = self.room.get_mut(..most).unwrap_or_default();
            let read = match read_at(file, room, from) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            self.hash.write(room.get(..read).unwrap_or_default());
            from += read as u64;
        }
        Ok(())
    }
}

/// Gives the folder `to` what `from` is besides what is in it. The dates come last, as whatever
/// else is done changes them.
#[expect(
    clippy::unnecessary_wraps,
    reason = "elsewhere there are rights, which must not get lost"
)]
pub(crate) fn finish_folder(
    from: &Folder,
    to: &Folder,
    about: &About,
    purpose: Purpose,
) -> io::Result<()> {
    to.copy_attributes(from, purpose.attributes());
    let _ = to.set_dates(about);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use maia_base::meant::Meant;

    use crate::fixture::Fixture;
    use crate::job::Task;
    use crate::transfer::Transfer;

    /// A name that ends in a dot can be there, though most programs make another of it.
    #[test]
    fn what_is_done_with_a_name_that_ends_in_a_dot_is_not_done_with_another() {
        let f = Fixture::new("dots");
        f.write("notes", "the other");
        f.folder("to");
        let dotted = f.path("notes.");
        let whole = PathBuf::from(format!(r"\\?\{}", dotted.display()));
        fs::write(&whole, "dotted").unwrap();
        let copied = f.run(Task::Copy(Transfer::new(
            vec![dotted.clone()],
            f.path("to"),
        )));
        assert_eq!(copied.problems.len(), 1, "{:?}", copied.made);
        let thrown = f.run(Task::Trash(vec![dotted.clone()]));
        assert_eq!(thrown.problems.len(), 1);
        assert_eq!(
            (f.read("notes"), whole.exists()),
            ("the other".into(), true)
        );
        assert!(f.run(Task::Delete(Meant::all([dotted]))).is_ok());
        assert!(fs::metadata(whole).is_err());
        assert_eq!(f.tree(), ["notes: the other", "to/"]);
    }
}
