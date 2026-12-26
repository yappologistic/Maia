//! Going through a whole file with a few threads.

use std::collections::BTreeMap;
use std::fs::File;
use std::ops::ControlFlow;
use std::os::unix::fs::FileExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use maia_base::work::{Cancel, lock, threads};

/// Bytes read in one go.
const PIECE: u64 = 1 << 20;
/// Threads at most. More would only wait for the disk or the memory.
const THREADS: usize = 4;
/// Pieces that may wait for a slow one before them.
const MOST_WAITING: u64 = 32;

/// One piece of a file, as a thread gets it.
pub(super) struct Piece<'a> {
    /// Its bytes, then those that were asked for from the next one.
    pub(super) bytes: &'a [u8],
    /// How many are its own.
    pub(super) own: usize,
}

/// Has `look` go over every piece of the first `size` bytes of a file, on several threads, and
/// hands what it found to `take` in the order of the file, with the byte up to which all is done.
/// Pieces are multiples of `unit` bytes, and each comes with `beyond` bytes of the one after it.
pub(super) fn run<R: Send>(
    file: &File,
    size: u64,
    (unit, beyond): (u64, usize),
    cancel: &Cancel,
    look: impl Fn(Piece<'_>) -> R + Sync,
    take: impl FnMut(R, u64) -> ControlFlow<()> + Send,
) {
    let piece = PIECE.next_multiple_of(unit.max(1));
    let count = size.div_ceil(piece);
    let next = AtomicU64::new(0);
    let order = Mutex::new(Order {
        waiting: BTreeMap::new(),
        done: 0,
        take,
    });
    let work = || {
        let mut buffer = vec![0; piece.min(size) as usize + beyond];
        while !cancel.is_cancelled() {
            let at = next.fetch_add(1, Ordering::Relaxed);
            if at >= count {
                break;
            }
            while at > lock(&order).done.saturating_add(MOST_WAITING) && !cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let start = at * piece;
            let own = piece.min(size - start) as usize;
            let wanted = (own + beyond).min((size - start) as usize);
            let bytes = buffer.get_mut(..wanted).unwrap_or_default();
            let length = read_at(file, bytes, start);
            let found = look(Piece {
                bytes: bytes.get(..length).unwrap_or_default(),
                own: own.min(length),
            });
            let mut order = lock(&order);
            if order
                .add(at, found, |done| size.min(done * piece))
                .is_break()
            {
                next.store(count, Ordering::Relaxed);
                break;
            }
        }
    };
    let extra = threads(THREADS).min(count as usize).saturating_sub(1);
    std::thread::scope(|scope| {
        for _ in 0..extra {
            scope.spawn(work);
        }
        work();
    });
}

struct Order<R, T> {
    waiting: BTreeMap<u64, R>,
    done: u64,
    take: T,
}

impl<R, T: FnMut(R, u64) -> ControlFlow<()>> Order<R, T> {
    fn add(&mut self, at: u64, found: R, end: impl Fn(u64) -> u64) -> ControlFlow<()> {
        self.waiting.insert(at, found);
        while let Some(found) = self.waiting.remove(&self.done) {
            self.done += 1;
            if (self.take)(found, end(self.done)).is_break() {
                // What the others still bring waits for a piece that never comes.
                self.done = u64::MAX;
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }
}

/// Fills `bytes` from `at` on, as far as the file goes, and says how far that was. What cannot be
/// read counts as its end.
pub(super) fn read_at(file: &File, bytes: &mut [u8], at: u64) -> usize {
    let mut length = 0;
    while let Some(rest) = bytes.get_mut(length..).filter(|rest| !rest.is_empty()) {
        match file.read_at(rest, at + length as u64) {
            Ok(0) => break,
            Ok(read) => length += read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    length
}
