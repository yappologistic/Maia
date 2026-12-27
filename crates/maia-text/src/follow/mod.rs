//! Following a file as it is written: a log, mostly.

mod filter;
#[cfg(test)]
mod tests;

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use maia_base::Wake;
use maia_base::files::open_plain;
use maia_base::work::{self, lock};

use crate::encoding::{Decoder, Encoding};
use crate::lines::Lines;
use crate::stamp::Stamp;
use crate::sys::Event;
use crate::sys::watch::{Stop, Watch};
pub use filter::Filter;

/// How much of a file is read when there is nothing to go on from: its end.
pub const TAIL: u64 = 1 << 20;
/// Bytes that wait to be taken. When more was written, the oldest are left out, as the newest are
/// what is looked at.
const MOST_WAITING: usize = 8 << 20;
/// A log that is written to all the time is taken in a few times a second, not at every write.
const REST: Duration = Duration::from_millis(150);

/// Lines kept of a file that is followed.
const MOST_LINES: usize = 100_000;
/// Bytes kept of them.
const MOST_BYTES: usize = 32 << 20;

/// What was read of a file already.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    /// Which file it was.
    pub stamp: Stamp,
    /// Where reading stopped.
    pub end: u64,
}

/// Follows a file until it is dropped.
pub struct Follower {
    news: Arc<Mutex<Option<News>>>,
    stop: Stop,
}

/// What was written since it was last asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    /// It does not go on from what was read before: the file was cut, or replaced by a new one, or
    /// so much was written that some is left out. It begins with a whole line.
    pub is_new_start: bool,
    /// The bytes.
    pub bytes: Vec<u8>,
}

impl Follower {
    /// Follows `path`, a text in this encoding, from what is `known` of it, or else from near its
    /// end. It costs nothing as long as nobody writes to the file.
    pub fn start(
        path: &Path,
        encoding: Encoding,
        known: Option<Known>,
        wake: Wake,
    ) -> Option<Self> {
        let news = Arc::new(Mutex::new(None));
        let stop = Stop::new()?;
        let mut worker = Worker {
            known,
            news: Arc::clone(&news),
            wake,
            encoding,
        };
        let watch = Watch::new(path, stop.clone());
        let path = path.to_owned();
        work::start("follow", move || worker.follow(&path, watch))?;
        Some(Self { news, stop })
    }

    /// What was written since the last time.
    pub fn take(&self) -> Option<News> {
        lock(&self.news).take()
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        self.stop.stop();
    }
}

struct Worker {
    encoding: Encoding,
    known: Option<Known>,
    news: Arc<Mutex<Option<News>>>,
    wake: Wake,
}

impl Worker {
    fn follow(&mut self, path: &Path, mut watch: Watch) {
        let mut event = Event::Changed;
        while event != Event::Stopped {
            if event == Event::Replaced {
                self.known = None;
                watch.renew();
            }
            if let Some(news) = self.look(path) {
                if news.is_new_start {
                    // Another file may be there without any word of it.
                    watch.renew();
                }
                self.give(news);
                if watch.stop().wait(REST) {
                    return;
                }
            }
            event = watch.wait();
        }
    }

    /// Reads what is new.
    fn look(&mut self, path: &Path) -> Option<News> {
        // Opened first and looked at then, so that both are about the same file.
        let mut file = open_plain(path)?;
        let stamp = Stamp::of(&file).ok()?;
        let size = stamp.size();
        let goes_on = |known: &Known| {
            known.stamp.is_same_file(&stamp)
                && (known.end..=known.end + MOST_WAITING as u64).contains(&size)
        };
        let known = self.known.filter(goes_on);
        let start = known.map_or_else(
            || {
                size.saturating_sub(TAIL)
                    .next_multiple_of(self.encoding.unit() as u64)
            },
            |known| known.end,
        );
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(start)).ok()?;
        file.take(size.saturating_sub(start))
            .read_to_end(&mut bytes)
            .ok()?;
        let is_new_start = known.is_none();
        self.known = Some(Known {
            stamp,
            end: start + bytes.len() as u64,
        });
        if is_new_start && start > 0 {
            drop_part_of_line(&mut bytes, self.encoding);
        }
        (is_new_start || !bytes.is_empty()).then_some(News {
            is_new_start,
            bytes,
        })
    }

    fn give(&self, new: News) {
        let mut news = lock(&self.news);
        match &mut *news {
            Some(waiting) if !new.is_new_start => {
                waiting.bytes.extend_from_slice(&new.bytes);
                if let Some(over) = waiting.bytes.len().checked_sub(MOST_WAITING + 1) {
                    let over = over.next_multiple_of(self.encoding.unit()) + self.encoding.unit();
                    waiting.bytes.drain(..over);
                    drop_part_of_line(&mut waiting.bytes, self.encoding);
                    waiting.is_new_start = true;
                }
            }
            _ => *news = Some(new),
        }
        drop(news);
        self.wake.wake();
    }
}

/// Text that begins somewhere in a line loses that one.
fn drop_part_of_line(bytes: &mut Vec<u8>, encoding: Encoding) {
    let end = encoding.line_ends(bytes).next();
    bytes.drain(..end.unwrap_or(bytes.len()));
}

/// The lines of a file that is followed: as many of the newest as are worth keeping.
#[derive(Clone, Debug, Default)]
pub struct Log {
    lines: Lines,
    decoder: Decoder,
    encoding: Encoding,
}

/// What became of the lines when there was news.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// They are others altogether.
    Started,
    /// There are more at the end, and so many are gone at the start.
    Added {
        /// Lines gone: what is known by its number has a lower one now.
        dropped: usize,
    },
}

impl Log {
    /// Goes on from lines that were read.
    pub fn new(lines: Lines, encoding: Encoding) -> Self {
        Self {
            lines,
            decoder: Decoder::new(encoding),
            encoding,
        }
    }

    /// Its lines.
    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    /// Takes in what was written.
    pub fn add(&mut self, news: &News) -> Change {
        if news.is_new_start {
            *self = Self::new(Lines::default(), self.encoding);
        }
        let text = self.decoder.read(&news.bytes);
        self.lines.append(text.trim_start_matches('\u{feff}'));
        // A quarter goes at a time, so that not every line that comes moves all the others.
        let count = self.lines.len();
        let mut dropped = if count > MOST_LINES {
            count - MOST_LINES * 3 / 4
        } else {
            0
        };
        let length = self.lines.text().len();
        if length > MOST_BYTES {
            let first_kept = self.lines.line_at(length - MOST_BYTES * 3 / 4) + 1;
            dropped = dropped.max(first_kept);
        }
        self.lines.drop_first(dropped);
        if news.is_new_start {
            Change::Started
        } else {
            Change::Added { dropped }
        }
    }
}
