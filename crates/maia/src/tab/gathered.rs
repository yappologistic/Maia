//! The trash of every disk in one list. There is no folder for it, so it is read as a whole.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::channel;

use maia_fs::listing::Batch;

use super::{Reading, Rules, Tab, Workshop};

/// What is in the trash of every disk, and the folders where that is.
pub type Trashed = io::Result<(Vec<PathBuf>, Batch)>;

impl Tab {
    /// Reads the trash of every disk.
    pub(super) fn read_trash(&mut self, rules: &Rules, shop: &Workshop) {
        let (send, answer) = channel();
        let (trash, wake) = (rules.trash.clone(), shop.wake.clone());
        shop.pool.run(move || {
            if send.send(crate::files::all_trashed(&trash)).is_ok() {
                wake.wake();
            }
        });
        self.reading = Reading::Trash(answer);
    }

    /// Whether the folders with what it shows are others than before. Said once.
    pub fn take_new_bins(&mut self) -> bool {
        std::mem::take(&mut self.has_new_bins)
    }
}
