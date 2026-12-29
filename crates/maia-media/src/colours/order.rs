//! The numbers that a folder of pictures is sorted by to go from red to violet.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::Wake;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

use super::palette::{palette, sort_number};
use crate::answers::{Answers, Kept, Reader, stamp};
use crate::thumbnail::{Maker, is_its_fault};
use crate::{photo_tools, picture};

/// Threads that read pictures for this, beside those that make thumbnails for the screen.
const WORKERS: usize = 2;
/// The side of the picture that is looked at: the smallest thumbnail that is shared, which most
/// pictures have already.
const SIDE: u32 = 128;

/// Knows where each picture goes in a folder sorted by colour.
#[derive(Debug)]
pub struct ColourOrder {
    answers: Answers<Numbers>,
    tools: Tools,
}

impl ColourOrder {
    /// `kept` is the file that the answers are kept in.
    pub fn new(maker: Arc<Maker>, tools: &Tools, kept: PathBuf, wake: Wake) -> Self {
        let numbers = Numbers {
            maker,
            kept: Kept::new(kept),
        };
        Self {
            answers: Answers::new("picture colours", WORKERS, numbers, wake),
            tools: tools.for_strangers(),
        }
    }

    /// Whether the name is one of a picture, which can be sorted by colour.
    pub fn can(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|end| end.to_str())
            .is_some_and(|end| picture::is_picture(end) || photo_tools::can_read(&self.tools, end))
    }

    /// The number a picture sorts by, see `sort_number`. None while it is being read, which
    /// begins with this, and for what is no picture: both go last. Never blocks.
    pub fn number(&self, path: &Path) -> Option<u64> {
        if !self.can(path) {
            return None;
        }
        self.answers.get(path).flatten()
    }

    /// The folders on show, each with everything under it. What was asked about pictures
    /// elsewhere is dropped.
    pub fn focus(&self, folders: &[PathBuf]) {
        self.answers.focus(folders);
    }

    /// Forgets what is known of a picture that has changed.
    pub fn forget(&self, path: &Path) {
        self.answers.forget(path);
    }

    /// Another number whenever something new is known.
    pub fn generation(&self) -> u64 {
        self.answers.generation()
    }
}

#[derive(Debug)]
struct Numbers {
    maker: Arc<Maker>,
    kept: Kept,
}

impl Reader for Numbers {
    /// None for a picture that cannot be read.
    type Answer = Option<u64>;

    fn read(&self, path: &Path, cancel: &Cancel) -> Option<Option<u64>> {
        let Some(stamp) = stamp(path) else {
            return Some(None);
        };
        if let Some(kept) = self.kept.get(path, stamp) {
            return Some(kept.parse().ok());
        }
        let modified = path.metadata().and_then(|about| about.modified()).ok();
        let picture = self.maker.make(path, modified, SIDE, cancel);
        if cancel.is_cancelled() {
            return None;
        }
        let number = picture.map(|picture| sort_number(&palette(&picture.pixels)));
        let written = number.map_or("-".to_owned(), |number| number.to_string());
        if number.is_some() || is_its_fault(path) {
            self.kept.put(path, stamp, written);
        }
        Some(number)
    }
}
