//! Return pressed before the answer to what is typed is there: it waits for that answer and then
//! does what it would have done. Any other key and any press of a button forgets it, so nothing
//! happens that nobody waits for.

use rune::{KeyEvent, Tx};

use crate::app::App;
use crate::panels::Id;
use crate::tab::Tab;

/// Where it was pressed.
pub enum Early {
    /// In the dialog that is open.
    Dialog(KeyEvent),
    /// In the filter of this panel.
    Filter(Id),
}

impl App {
    /// Does what Return was pressed for, once what is listed answers what is typed.
    pub fn poll_early(&mut self, tx: &mut Tx) -> bool {
        let waits = match &self.input.early {
            None => return false,
            Some(Early::Dialog(_)) => self.over.dialog.as_ref().is_some_and(|it| it.waits()),
            Some(Early::Filter(id)) => self.tab_of(*id).is_some_and(Tab::is_sifting),
        };
        if waits {
            return false;
        }
        match self.input.early.take() {
            Some(Early::Dialog(event)) => return self.dialog_key(&event, tx),
            Some(Early::Filter(id)) => self.filter_done(id, tx),
            None => {}
        }
        true
    }
}
