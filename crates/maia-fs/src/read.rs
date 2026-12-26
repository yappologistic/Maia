//! One folder's names, read with as few system calls as the kernel allows.

use std::ffi::CStr;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;

use rustix::fs::{AtFlags, FileType, Mode, OFlags, RawDir, StatxFlags, openat, statx};
use rustix::io::Errno;

/// Names the kernel hands over at a time; std asks for half as many.
const BUFFER: usize = 64 << 10;

/// A name in a folder and what it is, before asking the file itself.
#[derive(Clone, Copy, Debug)]
struct Found {
    /// Where the name starts in the arena; it ends in a nul.
    at: u32,
    length: u16,
    what: FileType,
}

/// The names in one folder. Reading another one reuses the memory.
#[derive(Debug, Default)]
pub struct Names {
    arena: Vec<u8>,
    found: Vec<Found>,
    buffer: Vec<MaybeUninit<u8>>,
}

impl Names {
    /// Reads every name in `folder`, `.` and `..` aside. An error partway keeps what came before
    /// it, as `ls` does.
    pub fn read(&mut self, folder: impl AsFd) -> io::Result<()> {
        self.arena.clear();
        self.found.clear();
        self.buffer.resize(BUFFER, MaybeUninit::uninit());
        let mut dir = RawDir::new(folder.as_fd(), &mut self.buffer);
        while let Some(entry) = dir.next() {
            let entry = match entry {
                Ok(entry) => entry,
                Err(Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            };
            let name = entry.file_name().to_bytes_with_nul();
            if matches!(name, b".\0" | b"..\0") {
                continue;
            }
            let at = u32::try_from(self.arena.len()).map_err(|_| io::ErrorKind::OutOfMemory)?;
            let mut what = entry.file_type();
            if what == FileType::Unknown {
                // Some file systems leave it out; then each file is asked.
                what = kind_at(folder.as_fd(), entry.file_name()).unwrap_or(FileType::Unknown);
            }
            self.arena.extend_from_slice(name);
            self.found.push(Found {
                at,
                length: (name.len() - 1).try_into().unwrap_or(0),
                what,
            });
        }
        Ok(())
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
            self.arena
                .get(at..at + usize::from(found.length))
                .unwrap_or_default()
        })
    }

    /// The name at `index` as system calls take it.
    pub fn name_c(&self, index: usize) -> &CStr {
        self.found
            .get(index)
            .and_then(|found| self.arena.get(found.at as usize..))
            .and_then(|bytes| CStr::from_bytes_until_nul(bytes).ok())
            .unwrap_or_default()
    }

    /// What the name at `index` is; a link is a link here, whatever it points to.
    pub fn what(&self, index: usize) -> FileType {
        self.found
            .get(index)
            .map_or(FileType::Unknown, |found| found.what)
    }

    /// Whether the name at `index` begins with a dot.
    pub fn hidden(&self, index: usize) -> bool {
        self.name(index).first() == Some(&b'.')
    }

    /// Whether the folder has something called `name`.
    pub fn has(&self, name: &[u8]) -> bool {
        (0..self.len()).any(|index| self.name(index) == name)
    }
}

fn kind_at(folder: BorrowedFd<'_>, name: &CStr) -> Option<FileType> {
    let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    let about = statx(folder, name, flags, StatxFlags::TYPE).ok()?;
    Some(FileType::from_raw_mode(about.stx_mode.into()))
}

/// Opens the folder at `path`, relative to `from`. With `follow` off, a link in its last place is
/// refused. Nothing is waited for, so a pipe in its place does no harm.
pub fn open_folder(from: impl AsFd, path: &Path, follow: bool) -> io::Result<OwnedFd> {
    let mut flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NONBLOCK;
    if !follow {
        flags |= OFlags::NOFOLLOW;
    }
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    Ok(openat(from, path, flags, Mode::empty())?)
}
