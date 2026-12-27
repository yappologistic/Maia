//! Files too large to read whole: only the part that is looked at is in memory.
//!
//! Text has an index that finds any line at once, however long the file is. What is not text is
//! shown byte by byte.

mod blocks;
mod copy;
mod index;
mod scan;
mod search;
#[cfg(test)]
mod tests;

use std::fs::File;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

use maia_base::Wake;
use maia_base::files::open_plain;
use maia_base::work::{self, Cancel, CancelOnDrop, lock};

use crate::encoding::{Encoding, Written};
use blocks::{Block, Blocks, LONGEST};
use index::Index;

pub use copy::{Copied, MOST_COPIED, Reader, hex, readable};
pub use search::{MOST_MATCHES, Search};

/// How a large file is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// As lines of text.
    Lines(Encoding),
    /// As its bytes.
    Bytes,
}

/// A large file that is being looked at. Its threads end with it.
///
/// It keeps to the size the file had when it was opened. One that is written to since is to be
/// opened again.
pub struct LargeFile {
    shared: Arc<Shared>,
    _cancel: CancelOnDrop,
}

#[derive(Debug)]
struct Shared {
    file: File,
    size: u64,
    block: u64,
    view: View,
    index: Mutex<Index>,
    blocks: Mutex<Blocks>,
    wake: Wake,
}

impl LargeFile {
    /// Opens a file, and begins to look for its lines. `None` when it cannot be read. For a
    /// worker, as opening may wait for a disk.
    pub fn open(path: &Path, view: View, wake: Wake) -> Option<Self> {
        let file = open_plain(path)?;
        let size = file.metadata().ok()?.len();
        let shared = Arc::new(Shared {
            file,
            size,
            block: index::block_of(size),
            view,
            index: Mutex::new(Index::new(size)),
            blocks: Mutex::default(),
            wake,
        });
        let cancel = Cancel::new();
        if let View::Lines(encoding) = view {
            let (shared, cancel) = (Arc::clone(&shared), cancel.clone());
            work::start("line index", move || {
                Index::build(
                    &shared.index,
                    &shared.file,
                    encoding,
                    (&cancel, &shared.wake),
                );
            })?;
        }
        Some(Self {
            shared,
            _cancel: CancelOnDrop(cancel),
        })
    }

    /// Bytes in the file.
    pub fn size(&self) -> u64 {
        self.shared.size
    }

    /// How it is shown.
    pub fn view(&self) -> View {
        self.shared.view
    }

    /// Lines found so far, and whether that is all of them. None when bytes are shown.
    pub fn lines(&self) -> (u64, bool) {
        lock(&self.shared.index).lines()
    }

    /// The part of the file that was searched for lines, from 0 to 1.
    pub fn progress(&self) -> f32 {
        lock(&self.shared.index).progress()
    }

    /// Has these lines read, and some around them. What was asked for before is given up. The
    /// file is held once, so call it with all that is in view, at every change of that.
    pub fn want_lines(&self, lines: Range<u64>) {
        let most = blocks::most_held(self.shared.block);
        let mut blocks = Vec::new();
        {
            let index = lock(&self.shared.index);
            let mut line = lines.start;
            while line < lines.end
                && blocks.len() < most
                && let Some((block, _)) = index.block_with(line)
            {
                blocks.push(block);
                let next = index.begin_before(block + 1);
                line = next.map_or(u64::MAX, |next| next.max(line + 1));
            }
        }
        self.want(blocks, most);
    }

    /// Has these bytes read, and some around them. As with [`want_lines`](Self::want_lines).
    pub fn want_bytes(&self, bytes: Range<u64>) {
        let most = blocks::most_held(self.shared.block);
        let end = bytes.end.min(self.shared.size).div_ceil(self.shared.block);
        let blocks = (bytes.start / self.shared.block..end).take(most);
        self.want(blocks.collect(), most);
    }

    fn want(&self, mut numbers: Vec<u64>, most: usize) {
        if let (Some(&first), Some(&last)) = (numbers.first(), numbers.last()) {
            // The ones beside them, so that scrolling does not wait.
            let end = self.shared.size.div_ceil(self.shared.block);
            numbers.extend(Some(last + 1).filter(|&next| next < end));
            numbers.extend(first.checked_sub(1));
            numbers.truncate(most);
        }
        let mut blocks = lock(&self.shared.blocks);
        if blocks.want(&numbers) && !blocks.is_reading {
            let shared = Arc::clone(&self.shared);
            blocks.is_reading = work::start("large file", move || shared.read_wanted()).is_some();
        }
    }

    /// A line as far as it is shown; `None` while it is not read yet. Tabs are still in it, as
    /// [`crate::lines::shown`] takes them.
    pub fn line(&self, line: u64) -> Option<String> {
        let View::Lines(encoding) = self.shared.view else {
            return None;
        };
        let (number, before) = lock(&self.shared.index).block_with(line)?;
        let block = Arc::clone(lock(&self.shared.blocks).get(number)?);
        // Nothing there means that the file was cut since.
        let bytes = block.line((line - before) as usize, encoding);
        Some(encoding.read(bytes).into_owned())
    }

    /// Some bytes; `None` while they are not read yet. Fewer at the end of the file.
    pub fn bytes(&self, bytes: Range<u64>) -> Option<Vec<u8>> {
        let end = bytes.end.min(self.shared.size);
        let size = self.shared.block;
        let mut out = Vec::new();
        let mut at = bytes.start;
        let blocks = lock(&self.shared.blocks);
        while at < end {
            let block = blocks.get(at / size)?;
            let from = (at % size) as usize;
            let to = ((end - at).min(size - at % size)) as usize + from;
            let part = block.bytes.get(from..to.min(block.bytes.len()))?;
            out.extend_from_slice(part);
            at += (to - from) as u64;
        }
        Some(out)
    }

    /// Searches the whole file. Small letters match capitals too, a query with a capital only
    /// itself; among bytes, pairs of digits (`de ad` or `0xdead`) are the bytes they stand for.
    /// `None` without a query.
    pub fn search(&self, query: &str) -> Option<Search> {
        Search::start(&self.shared, query)
    }

    /// For copying from the file, on a worker.
    pub fn reader(&self) -> Reader {
        Reader::new(Arc::clone(&self.shared))
    }
}

impl Shared {
    fn read_wanted(&self) {
        loop {
            let Some(number) = lock(&self.blocks).next() else {
                return;
            };
            let mut block = Block::read(&self.file, number, self.block);
            if let View::Lines(encoding) = self.view {
                block.find_lines(self.block, encoding);
            }
            lock(&self.blocks).add(block, blocks::most_held(self.block));
            self.wake.wake();
        }
    }
}

impl Block {
    fn find_lines(&mut self, size: u64, encoding: Encoding) {
        let own = self.bytes.get(..size as usize).unwrap_or(&self.bytes);
        let written = Written {
            encoding,
            has_mark: true,
        };
        let mark = written.mark();
        let text = if own.starts_with(mark) { mark.len() } else { 0 };
        let first = (self.number == 0).then_some(text);
        // One that begins right at the end of the block is in this one too: it is the end before
        // it that counts.
        let starts = first.into_iter().chain(encoding.line_ends(own));
        self.starts = starts.map(|start| start as u32).collect();
    }

    /// The line that begins at place `at` among those of this block.
    fn line(&self, at: usize, encoding: Encoding) -> &[u8] {
        let bytes = self
            .starts
            .get(at)
            .and_then(|&start| self.bytes.get(start as usize..));
        let bytes = bytes.unwrap_or_default();
        let bytes = bytes.get(..LONGEST).unwrap_or(bytes);
        let end = match self.starts.get(at + 1) {
            Some(next) => (next - self.starts.get(at).unwrap_or(next)) as usize,
            None => encoding.line_ends(bytes).next().unwrap_or(usize::MAX),
        };
        without_end(bytes.get(..end).unwrap_or(bytes), encoding)
    }
}

/// A line without its break, and without the half character where it was cut.
fn without_end(line: &[u8], encoding: Encoding) -> &[u8] {
    let ends: [&[u8]; 2] = match encoding {
        Encoding::Utf8 | Encoding::Western => [b"\n", b"\r"],
        Encoding::Utf16Little => [b"\n\0", b"\r\0"],
        Encoding::Utf16Big => [b"\0\n", b"\0\r"],
    };
    let mut line = line;
    if let Some(whole) = line.strip_suffix(ends[0]) {
        line = whole;
    } else if encoding == Encoding::Utf8
        && let Err(error) = std::str::from_utf8(line)
        && error.error_len().is_none()
    {
        line = line.get(..error.valid_up_to()).unwrap_or(line);
    }
    line.strip_suffix(ends[1]).unwrap_or(line)
}
