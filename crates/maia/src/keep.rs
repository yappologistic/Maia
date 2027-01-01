//! Writes down what is to be there the next time.

use maia_config::session::Session;

use crate::app::App;

mod left;
mod placed;
mod shared;

use left::Left;
pub(crate) use left::tab;
pub use placed::{Placed, Screen};
pub use shared::Files;

/// What has changed and is not written yet.
#[derive(Debug)]
pub struct Keep {
    files: shared::Keep,
    left: Left,
}

impl Keep {
    /// `files` and `session` are what was read just now. `leaves` when this window is how the
    /// person leaves things, and not one opened for some folder.
    pub fn new(files: Files, session: Session, leaves: bool) -> Self {
        Self {
            files: shared::Keep::new(files),
            left: Left::new(session, leaves),
        }
    }

    /// Settings that nothing on screen depends on have changed.
    pub fn settings(&mut self) {
        self.files.settings();
    }

    /// The window goes without a trace: the next one opens as if it had not been there.
    pub fn leave_nothing(&mut self) {
        self.left = Left::new(Session::default(), false);
    }
}

impl App {
    /// The settings have changed: they are written soon.
    pub fn keep_settings(&mut self) {
        self.keep.files.settings();
        self.settings_changed();
    }

    /// Bookmarks or something else that is remembered has changed.
    pub fn keep_saved(&mut self) {
        self.keep.files.saved();
    }

    /// Writes what has changed, and takes in what other windows wrote. Whether something is
    /// different by that, and when to ask again.
    pub fn poll_keep(&mut self, now: f64) -> (bool, Option<f64>) {
        let changed = self.poll_written();
        let due = self.write_files(now);
        let left = self.write_left(now);
        (changed, due.into_iter().chain(left).reduce(f64::min))
    }

    /// The window goes: everything is written before it does.
    pub fn finish(&mut self) {
        // First, as there may be little time.
        self.keep_drafts();
        self.keep_workspace();
        self.finish_files();
        self.finish_jobs();
        // What was being saved is there now, or could not be.
        self.keep_drafts();
        if let Some(picking) = &mut self.picking {
            // One window that asked for a file is not how the person left things.
            return picking.tell();
        }
        self.finish_left();
        self.answer_on_leaving();
        self.start_next();
    }
}
