use std::io;
use std::path::{Path, PathBuf};

use maia_base::own::door;

use crate::place::{Folders, Session};
use crate::single::{LONGEST, PATIENCE};

/// Where the window of this session listens.
pub(crate) fn place(_: &Folders, session: &Session) -> PathBuf {
    door::place(&format!("maia{}", session.display_name))
}

/// Says `message` to who listens at `place`; whether it was taken.
pub(crate) fn say(place: &Path, message: &[u8]) -> io::Result<bool> {
    door::say(place, message, PATIENCE)
}

/// The right to be the one Maia of this session. It ends when this is dropped.
#[derive(Debug)]
pub(crate) struct Listener(door::Listener);

/// Becomes the one that listens at `place`; `None` while another does.
pub(crate) fn claim(place: &Path) -> io::Result<Option<Listener>> {
    Ok(door::claim(place)?.map(Listener))
}

impl Listener {
    /// Has `take` answer each message that comes, for as long as the program runs.
    pub(crate) fn answer(&self, take: impl FnMut(&[u8]) -> bool) {
        self.0.answer(LONGEST, PATIENCE, take);
    }
}
