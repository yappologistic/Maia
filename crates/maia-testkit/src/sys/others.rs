//! macOS and Windows.

use std::path::Path;

use maia_base::tool::Tool;

use crate::needs::{MOUNTING, found};

/// Where a window of the whole program opens: the screen of whoever runs the test.
#[derive(Debug)]
pub struct Screen;

impl Screen {
    /// It is there.
    pub fn open() -> Option<Self> {
        Some(Self)
    }

    /// Has the window of `tool` open on it.
    pub fn show(&self, tool: Tool) -> Tool {
        tool
    }
}

/// A disk that does not answer. No system but Linux has one to give.
#[derive(Debug)]
pub enum SilentDisk {}

impl SilentDisk {
    /// `None`: a test that needs one has nothing to test with here.
    pub fn mount(_: &Path) -> Option<Self> {
        found(MOUNTING, None)
    }

    /// Does `work`, which has nothing to wait for.
    pub fn is_not_waited_for<T>(&self, _: &str, _: impl FnOnce() -> T) -> T {
        match *self {}
    }

    /// Takes it away, which ends the wait of all who asked it.
    pub fn take_away(self) {}
}
