//! An open folder. What is done in it is done by the names in it, so nobody who swaps a folder
//! on the way there for a link leads it elsewhere.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use crate::names;
use crate::paths;
pub use crate::sys::folder::Folder;
use crate::sys::folder::{self as system, Buffer};
use crate::sys::places;

/// How long a change is unsure on most disks. The longest step of a system's clock is a third of it.
const STEP: Duration = Duration::from_millis(50);

/// What a name in a folder stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// It has bytes to read.
    File,
    /// It has names in it.
    Folder,
    /// It leads elsewhere: a symbolic link, or a junction. Whoever looks at a name sees the link
    /// and never what it leads to.
    Link,
    /// A device, a pipe or a socket. Reading one can wait for ever, or never end.
    Special,
    /// The disk does not say.
    #[default]
    Unknown,
}

/// Tells one file from every other, whatever it is called.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Id {
    /// The number of its file system.
    pub disk: u64,
    /// Its number there.
    pub number: u128,
}

impl Id {
    /// Of an open file.
    pub fn of(file: &File) -> io::Result<Self> {
        system::id_of(file)
    }

    /// Whether it is a folder that the system or the person cannot do without: the system's own,
    /// those that hold everybody's programs and files, and the person's home with all it is in.
    fn is_needed(&self) -> bool {
        static NEEDED: LazyLock<Vec<Id>> = LazyLock::new(needed);
        NEEDED.contains(self)
    }
}

fn needed() -> Vec<Id> {
    let mut paths = places::needed();
    paths.extend(paths::home().ancestors().map(Path::to_owned));
    let ids = paths.iter().flat_map(|path| {
        // Some of them are links, and neither those nor what they lead to may go.
        let itself = path
            .parent()
            .zip(path.file_name())
            .and_then(|(above, name)| Some(Folder::open(above, true).ok()?.look(name).ok()?.id));
        let real = Folder::open(path, true).and_then(|folder| folder.id()).ok();
        [itself, real].into_iter().flatten()
    });
    ids.collect()
}

/// What a disk is, as far as reading from it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    /// One of this computer.
    Local,
    /// Across a network: slow, and stuck when the other end is gone.
    Network,
    /// The system's own, such as `/proc`: enormous, endless, or changed by being read.
    System,
}

impl Medium {
    /// Of the disk that `path` is on. This asks the disk, which can take long.
    pub fn of(path: &Path) -> io::Result<Self> {
        system::medium(path)
    }
}

/// Whether the disk that `path` is on says only of one file after the other that it has taken it:
/// one on a network, or one that a program is. [`Folder::flush`] is no answer of theirs. This asks
/// the disk, which can take long.
pub fn answers_by_file(path: &Path) -> bool {
    Medium::of(path).is_ok_and(|medium| medium == Medium::Network) || system::is_a_program(path)
}

/// Whose a file is, and what they may do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rights {
    /// The twelve bits of it.
    pub mode: u32,
    /// The number of its owner.
    pub user: u32,
    /// The number of its group.
    pub group: u32,
}

/// What a file is, besides its bytes and its name.
#[derive(Clone, Copy, Debug)]
pub struct About {
    /// What it is itself; a link is a link.
    pub kind: Kind,
    /// Which one it is.
    pub id: Id,
    /// Its length in bytes.
    pub size: u64,
    /// What it takes on the disk, in bytes. Less than its length means that parts of it are not
    /// there: holes, or shrunk.
    pub used: u64,
    /// The names it has. 0 when that was not told, as Windows does not along with the names of a
    /// folder.
    pub links: u64,
    /// When it was last read.
    pub accessed: SystemTime,
    /// When its bytes last changed.
    pub modified: SystemTime,
    /// When anything about it last changed, its name and rights too. Nobody can set this one.
    pub changed: SystemTime,
    /// When it was made, where that is told along with the rest.
    pub created: Option<SystemTime>,
    /// It is marked as one not to show, whatever it is called.
    pub is_hidden: bool,
    /// It is marked as one of the system's own.
    pub is_system: bool,
    /// Its bytes are with a service on the network and come when they are read.
    pub is_away: bool,
    /// Whose it is and what they may do, where files have that (see
    /// [`PERMISSIONS`](crate::can::PERMISSIONS)).
    pub rights: Option<Rights>,
}

impl About {
    /// Of an open file.
    pub fn of(file: &File) -> io::Result<Self> {
        system::about(file)
    }

    /// Of what is at `path`, links followed. Nothing is opened that would have to wait.
    pub fn at(path: &Path) -> io::Result<Self> {
        system::about_at(path)
    }

    /// Refuses what must not be deleted, moved or renamed: see [`Id::is_needed`].
    pub fn may_go(&self) -> io::Result<()> {
        if self.id.is_needed() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the computer can't do without it, so it stays as it is",
            ));
        }
        Ok(())
    }

    /// How long it takes until a change from then on is sure to show in the times. The clocks of
    /// disks go in steps, so of two changes in one step the second leaves no trace; until then
    /// the same size and times do not prove the same bytes.
    pub fn unsure_for(&self) -> Duration {
        /// Some disks count in steps of two seconds.
        const COARSE: Duration = Duration::from_millis(2100);
        let now = SystemTime::now();
        let rest = |at: SystemTime| {
            let in_second = at.duration_since(SystemTime::UNIX_EPOCH).ok()?;
            let is_coarse = in_second.subsec_nanos() == 0;
            let step = if is_coarse { COARSE } else { STEP };
            // A disk on the network has a clock of its own, which may be ahead a little.
            match now.duration_since(at) {
                Ok(ago) => step.checked_sub(ago),
                Err(ahead) => (ahead.duration() < step).then(|| step + ahead.duration()),
            }
        };
        let rests = [self.changed, self.modified].into_iter().filter_map(rest);
        rests.max().unwrap_or_default()
    }

    /// Whether it is a folder.
    pub fn is_folder(&self) -> bool {
        self.kind == Kind::Folder
    }
}

/// A name in a folder and what it is, before asking the file itself.
#[derive(Clone, Copy, Debug)]
struct Found {
    /// Where the name starts among the others.
    at: u32,
    length: u16,
    kind: Kind,
}

/// The names in one folder, read with as few calls as the system allows. Reading another one
/// reuses the memory.
#[derive(Debug, Default)]
pub struct Names {
    bytes: Vec<u8>,
    found: Vec<Found>,
    /// What each is, where the system says so along with the names.
    about: Vec<About>,
    buffer: Buffer,
}

impl Names {
    /// Reads every name in `folder`, `.` and `..` aside, once for each time it is opened. An error
    /// partway keeps what came before it, as `ls` does.
    pub fn read(&mut self, folder: &Folder) -> io::Result<()> {
        self.bytes.clear();
        self.found.clear();
        self.about.clear();
        let (bytes, found, all) = (&mut self.bytes, &mut self.found, &mut self.about);
        system::read(folder, &mut self.buffer, |name, kind, about| {
            let at = u32::try_from(bytes.len()).map_err(|_| io::ErrorKind::OutOfMemory)?;
            let length = u16::try_from(name.len()).map_err(|_| io::ErrorKind::InvalidFilename)?;
            bytes.extend_from_slice(name);
            found.push(Found { at, length, kind });
            all.extend(about);
            Ok(())
        })
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.found.len()
    }

    /// Whether the folder is empty.
    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    /// The name at `index`; empty past the end.
    pub fn name(&self, index: usize) -> &[u8] {
        self.found.get(index).map_or(&[], |found| {
            let at = found.at as usize;
            let end = at + usize::from(found.length);
            self.bytes.get(at..end).unwrap_or_default()
        })
    }

    /// The name at `index` as the system takes it.
    pub fn os(&self, index: usize) -> &OsStr {
        // Every name was given to us as the bytes of one.
        system::name(self.name(index))
    }

    /// What the name at `index` is; a link is a link here, whatever it leads to.
    pub fn what(&self, index: usize) -> Kind {
        self.found
            .get(index)
            .map_or(Kind::Unknown, |found| found.kind)
    }

    /// What is known of the file at `index` of the names of `folder`. Where the system says it
    /// along with the names nothing is asked, and it does not say then how many names a file has.
    pub fn look(&self, folder: &Folder, index: usize) -> io::Result<About> {
        match self.about.get(index) {
            Some(about) => Ok(*about),
            None => folder.look(self.os(index)),
        }
    }

    /// The length of the file at `index` of the names of `folder`, and what it is, for when that is
    /// all there is to know.
    pub fn size(&self, folder: &Folder, index: usize) -> io::Result<(u64, Kind)> {
        match self.about.get(index) {
            Some(about) => Ok((about.size, about.kind)),
            None => folder.size(self.os(index)),
        }
    }

    /// Whether the name at `index` is not to be shown: by what it is called or, where the system
    /// says so along with the names, by how it is marked.
    pub fn hidden(&self, index: usize) -> bool {
        names::is_hidden(self.name(index))
            || self.about.get(index).is_some_and(|about| about.is_hidden)
    }

    /// Whether the name at `index` is hidden or begins with a dot. What does is a program's own on
    /// every system, also where it is shown.
    pub fn is_private(&self, index: usize) -> bool {
        self.name(index).first() == Some(&b'.') || self.hidden(index)
    }

    /// Whether the folder has something called `name`.
    pub fn has(&self, name: &[u8]) -> bool {
        (0..self.len()).any(|index| self.name(index) == name)
    }
}

#[cfg(test)]
mod tests;
