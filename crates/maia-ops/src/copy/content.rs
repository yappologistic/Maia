//! The bytes of one file into another: shared where the disk can, else moved inside the kernel,
//! else through a buffer. Holes stay holes.

use std::cell::RefCell;
use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};

use rustix::fs::{SeekFrom, Stat, copy_file_range, ftruncate, ioctl_ficlone, seek};
use rustix::io::Errno;

use crate::job::state::State;

/// Up to this size a file goes through a buffer: two calls, where a copy inside the kernel sets
/// up more than it saves.
const SMALL: u64 = 128 << 10;
/// The buffer for larger ones.
const BUFFER: usize = 1 << 20;
/// What the kernel is asked to copy at a time, which is how soon a pause or a cancel is seen.
const AT_ONCE: u64 = 8 << 20;

/// Which short cuts are still worth trying between two disks. A refusal is remembered, so that
/// it costs one call and not one for each file.
#[derive(Debug)]
pub(crate) struct Ways {
    share: AtomicBool,
    kernel: AtomicBool,
}

impl Default for Ways {
    fn default() -> Self {
        Self {
            share: AtomicBool::new(true),
            kernel: AtomicBool::new(true),
        }
    }
}

#[cfg(test)]
impl Ways {
    /// Leaves out some of the ways.
    pub(super) fn refuse(&self, share: bool, kernel: bool) {
        self.share.store(!share, Ordering::Relaxed);
        self.kernel.store(!kernel, Ordering::Relaxed);
    }
}

/// How the bytes came over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// Both files share them on the disk: nothing was written that could come back different.
    Shared,
    /// They were written.
    Written,
}

thread_local! {
    static BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Copies `from` into the empty `to`. `about` is `from`'s. With `hash`, every byte goes through
/// it, those of holes as the zeros they read as.
pub(crate) fn copy(
    from: &File,
    to: &File,
    about: &Stat,
    ways: &Ways,
    state: &State,
    hash: Option<&mut DefaultHasher>,
) -> io::Result<Came> {
    let length = u64::try_from(about.st_size).unwrap_or(0);
    if length > 0 && ways.share.load(Ordering::Relaxed) {
        match ioctl_ficlone(to, from) {
            Ok(()) => {
                // A copy that is checked counts each byte twice, and these need no check.
                state.add_bytes(if hash.is_some() { 2 * length } else { length });
                return Ok(Came::Shared);
            }
            // This file may be the odd one (written to right now, not copied on write).
            Err(Errno::INVAL | Errno::PERM | Errno::TXTBSY | Errno::BUSY) => {}
            Err(_) => ways.share.store(false, Ordering::Relaxed),
        }
    }
    let mut run = Run {
        from,
        to,
        ways,
        state,
        hash,
    };
    // Fewer blocks than its length needs: some of it is holes.
    let sparse = (about.st_blocks as u64).saturating_mul(512) < length;
    if sparse {
        run.around_holes(length)?;
    } else {
        run.from(0, length)?;
    }
    Ok(Came::Written)
}

struct Run<'a> {
    from: &'a File,
    to: &'a File,
    ways: &'a Ways,
    state: &'a State,
    hash: Option<&'a mut DefaultHasher>,
}

impl Run<'_> {
    /// Copies from `at` to the end of the file, wherever that is by now: some files only tell
    /// their length by being read, and others grow.
    fn from(&mut self, at: u64, length: u64) -> io::Result<()> {
        if self.hash.is_none() && length > SMALL && self.ways.kernel.load(Ordering::Relaxed) {
            return self.in_kernel(at, u64::MAX, length);
        }
        self.through_buffer(at, u64::MAX, length).map(drop)
    }

    /// Copies `at..end` inside the kernel, going on through a buffer where it will not.
    fn in_kernel(&mut self, mut at: u64, end: u64, length: u64) -> io::Result<()> {
        let begin = at;
        while at < end {
            self.state.check()?;
            let (mut read, mut write) = (at, at);
            let ask = usize::try_from((end - at).min(AT_ONCE)).unwrap_or(BUFFER);
            match copy_file_range(self.from, Some(&mut read), self.to, Some(&mut write), ask) {
                // Nothing at the very start: the file does not say its length, or the kernel
                // does not know how. The buffer finds out.
                Ok(0) if at == begin => return self.through_buffer(at, end, length).map(drop),
                Ok(0) => return Ok(()),
                Ok(n) => {
                    at += n as u64;
                    self.state.add_bytes(n as u64);
                }
                Err(Errno::INTR | Errno::AGAIN) => {}
                Err(
                    Errno::XDEV
                    | Errno::NOSYS
                    | Errno::INVAL
                    | Errno::OPNOTSUPP
                    | Errno::PERM
                    | Errno::BADF,
                ) => {
                    self.ways.kernel.store(false, Ordering::Relaxed);
                    return self.through_buffer(at, end, length).map(drop);
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// Copies `at..end`, or to the end of the file, and says where it got to.
    fn through_buffer(&mut self, mut at: u64, end: u64, length: u64) -> io::Result<u64> {
        // A small file is read whole at once, with a byte of room to see that it ends there.
        let size = usize::try_from(length.saturating_add(1))
            .unwrap_or(BUFFER)
            .clamp(4 << 10, BUFFER);
        BYTES.with_borrow_mut(|bytes| {
            if bytes.len() < size {
                bytes.resize(size, 0);
            }
            while at < end {
                self.state.check()?;
                let most = usize::try_from(end - at).unwrap_or(size).min(size);
                let room = bytes.get_mut(..most).unwrap_or_default();
                let n = match self.from.read_at(room, at) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                };
                let read = bytes.get(..n).unwrap_or_default();
                self.to.write_all_at(read, at)?;
                if let Some(hash) = &mut self.hash {
                    hash.write(read);
                }
                at += n as u64;
                self.state.add_bytes(n as u64);
                if n < most && at >= length {
                    // Short of what was asked for and as long as it said it is: its end.
                    break;
                }
            }
            Ok(at)
        })
    }

    /// Copies only what is there of a file with holes, and makes it as long.
    fn around_holes(&mut self, length: u64) -> io::Result<()> {
        let mut at = 0;
        while at < length {
            let start = match seek(self.from, SeekFrom::Data(at)) {
                Ok(start) => start.min(length),
                // Nothing but a hole to the end.
                Err(Errno::NXIO) => length,
                Err(_) => at,
            };
            self.hole(start - at)?;
            if start >= length {
                break;
            }
            let end = match seek(self.from, SeekFrom::Hole(start)) {
                Ok(end) if end > start => end.min(length),
                _ => length,
            };
            if self.hash.is_none() && self.ways.kernel.load(Ordering::Relaxed) {
                self.in_kernel(start, end, end - start)?;
            } else if self.through_buffer(start, end, end - start)? < end {
                // It became shorter meanwhile. What there is of it is copied.
                return Ok(());
            }
            at = end;
        }
        Ok(ftruncate(self.to, length)?)
    }

    /// Goes past a hole: nothing is written, and the hash gets the zeros that will be read.
    fn hole(&mut self, mut length: u64) -> io::Result<()> {
        if let Some(hash) = &mut self.hash {
            let zeros = [0_u8; 16 << 10];
            let mut left = length;
            while left > 0 {
                let n = left.min(zeros.len() as u64);
                hash.write(zeros.get(..n as usize).unwrap_or_default());
                left -= n;
                if left.is_multiple_of(AT_ONCE) {
                    self.state.check()?;
                }
            }
        }
        while length > 0 {
            let n = length.min(AT_ONCE);
            self.state.add_bytes(n);
            length -= n;
        }
        Ok(())
    }
}
