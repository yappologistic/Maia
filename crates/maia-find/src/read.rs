//! Reading files in the middle of a walk, with few system calls and little memory.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use maia_base::folder::Folder;

/// The first read of a file. Most are smaller, and are read in one go.
pub(crate) const BLOCK: usize = 64 << 10;

/// Opens the file at `path`, which nobody is to write to before it is closed (see
/// [`Folder::file_at_rest`]). A link is refused, and nothing is waited for.
pub(crate) fn open_at_rest(path: &Path) -> io::Result<File> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    Folder::open(folder, true)?.file_at_rest(name)
}

/// Memory to read into, used again for every file.
#[derive(Debug, Default)]
pub(crate) struct Buffer {
    bytes: Vec<u8>,
    filled: usize,
}

impl Buffer {
    /// What was read.
    pub(crate) fn bytes(&self) -> &[u8] {
        self.bytes.get(..self.filled).unwrap_or_default()
    }

    /// Forgets what was read, and lets go of the memory a large file took.
    pub(crate) fn clear(&mut self) {
        self.filled = 0;
        if self.bytes.len() > 16 * BLOCK {
            self.bytes = Vec::new();
        }
    }

    /// Drops the first `count` bytes read.
    pub(crate) fn drop_start(&mut self, count: usize) {
        let count = count.min(self.filled);
        self.bytes.copy_within(count..self.filled, 0);
        self.filled -= count;
    }

    /// Reads on from `file` until there are `until` bytes or it ends. True at its end.
    pub(crate) fn fill(&mut self, file: &mut File, until: usize) -> io::Result<bool> {
        if self.bytes.len() < until {
            self.bytes.resize(until, 0);
        }
        while let Some(room) = self.bytes.get_mut(self.filled..until)
            && !room.is_empty()
        {
            match file.read(room) {
                Ok(0) => return Ok(true),
                Ok(read) => self.filled += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(false)
    }
}

/// Whether a file that begins with `start` is not text. Git decides the same way: a nul near the
/// beginning.
pub(crate) fn is_binary(start: &[u8]) -> bool {
    let start = start.get(..8000).unwrap_or(start);
    memchr::memchr(0, start).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Tree;

    #[test]
    fn a_file_is_read_in_pieces_that_join() {
        let tree = Tree::new();
        let text: Vec<u8> = (0..200_000_u32).map(|n| (n % 251) as u8).collect();
        let path = tree.file("a", &text);
        let mut file = open_at_rest(&path).unwrap();
        let mut buffer = Buffer::default();
        assert!(!buffer.fill(&mut file, 1000).unwrap());
        assert_eq!(buffer.bytes(), &text[..1000]);
        buffer.drop_start(900);
        assert!(!buffer.fill(&mut file, 5000).unwrap());
        assert_eq!(buffer.bytes(), &text[900..5900]);
        assert!(buffer.fill(&mut file, 1 << 20).unwrap());
        assert_eq!(buffer.bytes(), &text[900..]);
    }

    #[test]
    fn links_and_pipes_are_no_trap() {
        let tree = Tree::new();
        tree.file("a", "x");
        if tree.link("a", "link") {
            assert!(open_at_rest(&tree.path("link")).is_err());
        }
        if maia_testkit::pipe(&tree.path("pipe")) {
            let mut pipe = open_at_rest(&tree.path("pipe")).unwrap();
            assert!(Buffer::default().fill(&mut pipe, 10).unwrap(), "at its end");
        }
    }
}
