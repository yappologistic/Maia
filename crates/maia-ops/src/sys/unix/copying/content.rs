//! The bytes of one file into another: moved inside the kernel where it can, else through a
//! buffer. Holes stay holes.

use std::cell::RefCell;
use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};

use maia_base::folder::About;
use rustix::fs::{SeekFrom, ftruncate, seek};
use rustix::io::Errno;

use super::system;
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

impl Ways {
    /// Whether it is worth trying to have two files share their bytes.
    pub(super) fn may_share(&self) -> bool {
        self.share.load(Ordering::Relaxed)
    }

    /// The disk has no such thing, or the two are on different ones.
    pub(crate) fn never_share(&self) {
        self.share.store(false, Ordering::Relaxed);
    }

    /// The same of copying inside the kernel.
    pub(super) fn never_in_kernel(&self) {
        self.kernel.store(false, Ordering::Relaxed);
    }
}

thread_local! {
    static BYTES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Copies `from` into the empty `to`. `about` is `from`'s. With `hash`, every byte goes through
/// it, read from where the disk says that there are holes too: a check must not rest on that.
///
/// Gives how far it came. Short of `about`'s length that is not all of it.
pub(crate) fn copy(
    from: &File,
    to: &File,
    about: &About,
    ways: &Ways,
    state: &State,
    hash: Option<&mut DefaultHasher>,
) -> io::Result<u64> {
    let length = about.size;
    let mut run = Run {
        from,
        to,
        ways,
        state,
        hash,
    };
    // Less than its length needs: some of it is holes.
    let reached = if about.used < length && system::can_have_holes(from) {
        run.around_holes(length)?
    } else {
        run.from(0, length)?
    };
    if reached < length && from.metadata()?.len() < length {
        return Err(io::Error::other(
            "it became shorter while it was being copied",
        ));
    }
    Ok(reached)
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
    /// their length by being read, and others grow. Says where that was.
    fn from(&mut self, at: u64, length: u64) -> io::Result<u64> {
        if self.hash.is_none() && length > SMALL && self.ways.kernel.load(Ordering::Relaxed) {
            return self.in_kernel(at, u64::MAX, length);
        }
        self.through_buffer(at, u64::MAX, length, false)
    }

    /// Copies `at..end` inside the kernel, going on through a buffer where it will not. Says how
    /// far that was.
    fn in_kernel(&mut self, mut at: u64, end: u64, length: u64) -> io::Result<u64> {
        let begin = at;
        while at < end {
            self.state.check()?;
            let ask = usize::try_from((end - at).min(AT_ONCE)).unwrap_or(BUFFER);
            match system::range(self.from, self.to, at, ask) {
                // Nothing at the very start: the file does not say its length, or the kernel
                // does not know how. The buffer finds out.
                Ok(0) if at == begin => return self.through_buffer(at, end, length, false),
                Ok(0) => return Ok(at),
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
                    self.ways.never_in_kernel();
                    return self.through_buffer(at, end, length, false);
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(at)
    }

    /// Copies `at..end`, or to the end of the file, which it says is at `length`. Of a `hole` only
    /// what is no zeros is written. Says how far that was.
    fn through_buffer(
        &mut self,
        mut at: u64,
        end: u64,
        length: u64,
        hole: bool,
    ) -> io::Result<u64> {
        // A small file is read whole at once, with a byte of room to see that it ends there.
        let size = usize::try_from(length.saturating_sub(at).saturating_add(1))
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
                if !hole || read.iter().any(|&byte| byte != 0) {
                    self.to.write_all_at(read, at)?;
                }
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
    fn around_holes(&mut self, length: u64) -> io::Result<u64> {
        let mut at = 0;
        while at < length {
            let start = match seek(self.from, SeekFrom::Data(at)) {
                Ok(start) => start.min(length),
                // Nothing but a hole to the end.
                Err(Errno::NXIO) => length,
                Err(_) => at,
            };
            if self.hash.is_none() {
                self.pass(start - at);
            } else {
                let reached = self.through_buffer(at, start, start, true)?;
                if reached < start {
                    return Ok(reached);
                }
            }
            if start >= length {
                break;
            }
            let end = match seek(self.from, SeekFrom::Hole(start)) {
                Ok(end) if end > start => end.min(length),
                _ => length,
            };
            let reached = if self.hash.is_none() && self.ways.kernel.load(Ordering::Relaxed) {
                self.in_kernel(start, end, end)?
            } else {
                self.through_buffer(start, end, end, false)?
            };
            // What is missing would read as zeros in the copy, which nobody ever wrote.
            if reached < end {
                return Ok(reached);
            }
            at = end;
        }
        // Cut off where there was a hole, which nobody read.
        let now = self.from.metadata()?.len();
        if now < length {
            return Ok(now);
        }
        ftruncate(self.to, length)?;
        Ok(length)
    }

    /// Counts a hole as done, of which nothing is written.
    fn pass(&self, mut length: u64) {
        while length > 0 {
            let n = length.min(AT_ONCE);
            self.state.add_bytes(n);
            length -= n;
        }
    }
}
