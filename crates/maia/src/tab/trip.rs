//! Which way a list came into sight, for it to come from there where things glide.

use std::path::Path;
use std::time::{Duration, Instant};

use maia_ui::Whence;

/// A list that comes sooner than this after the last one is there at once: who goes through ten
/// folders wants to see the tenth, and not ten that move.
const HURRY: Duration = Duration::from_millis(300);
/// By then what moved has long been in its place.
const OVER: Duration = Duration::from_secs(1);

/// The way of the list of a tab.
#[derive(Clone, Copy, Debug, Default)]
pub struct Trip {
    /// Where the next one comes from.
    next: Option<Whence>,
    /// Where the one that is there came from.
    shown: Option<Whence>,
    /// How many came.
    count: u32,
    /// When the last one did.
    at: Option<Instant>,
}

impl Trip {
    /// The person goes from the folder `here` to `there`: what lies in a folder is to the right of
    /// it, and what is somewhere else comes up from below.
    pub(super) fn begin(&mut self, here: &Path, there: &Path) {
        self.next = (!here.as_os_str().is_empty()).then(|| {
            if here == there {
                Whence::Below
            } else if there.starts_with(here) {
                Whence::Right
            } else if here.starts_with(there) {
                Whence::Left
            } else {
                Whence::Below
            }
        });
    }

    /// The list of the place is there.
    pub(super) fn arrive(&mut self) {
        let is_hurried = self.at.is_some_and(|at| at.elapsed() < HURRY);
        self.shown = self.next.take().filter(|_| !is_hurried);
        self.count = self.count.wrapping_add(1);
        self.at = Some(Instant::now());
    }

    /// The same items are shown another way.
    pub(super) fn turn(&mut self) {
        self.next = Some(Whence::Below);
        self.arrive();
    }

    /// Where the list comes from and the how manyth it is, as long as that can be seen.
    pub fn shown(&self) -> Option<(Whence, u32)> {
        let is_new = self.at.is_some_and(|at| at.elapsed() < OVER);
        Some((self.shown.filter(|_| is_new)?, self.count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_comes_from_the_side_that_is_gone_to() {
        let from = |here: &str, there: &str| {
            let mut trip = Trip::default();
            trip.begin(Path::new(here), Path::new(there));
            trip.arrive();
            trip.shown().map(|(from, _)| from)
        };
        assert_eq!(from("/a", "/a/b/c"), Some(Whence::Right));
        assert_eq!(from("/a/b", "/a"), Some(Whence::Left));
        assert_eq!(from("/a/b", "/a/c"), Some(Whence::Below));
        assert_eq!(from("", "/a"), None, "the first one is just there");
    }

    #[test]
    fn who_hurries_through_folders_sees_them_stand() {
        let mut trip = Trip::default();
        trip.begin(Path::new("/a"), Path::new("/a/b"));
        trip.arrive();
        assert!(trip.shown().is_some());
        trip.begin(Path::new("/a/b"), Path::new("/a/b/c"));
        trip.arrive();
        assert_eq!(trip.shown(), None);
    }
}
