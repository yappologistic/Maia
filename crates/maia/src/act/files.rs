//! Commands that change files, and the clipboard.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use maia_base::words::THE_BIN;
use maia_config::Command;
use maia_ops::{Conflict, Task};
use rune::Tx;

use crate::app::App;
use crate::clipboard::{self, Files};
use crate::files::{How, NEW_FILE, Order, choose_next_part, on_clipboard, what};

impl App {
    pub(super) fn run_files(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Copy => self.put_on_clipboard(false, tx),
            Command::Cut => self.put_on_clipboard(true, tx),
            Command::Paste => self.paste(tx),
            Command::Trash => {
                let paths = self.tab().targets();
                if paths.iter().any(|path| self.engines.around.bin.holds(path)) {
                    self.ask_delete(paths);
                } else {
                    self.trash(paths);
                }
            }
            Command::DeletePermanent => {
                let paths = self.tab().targets();
                self.ask_delete(paths);
            }
            Command::Duplicate => {
                let paths = self.tab().targets();
                let into = self.tab().path.clone();
                self.transfer(paths, into, false, Conflict::KeepBoth);
            }
            Command::NewFolder => self.make(true),
            Command::NewFile => self.make(false),
            Command::Rename if self.underway.rename.is_some() => {
                self.underway
                    .rename
                    .iter_mut()
                    .for_each(|it| choose_next_part(&mut it.edit));
            }
            Command::Rename => {
                let mut paths = self.tab().targets();
                match paths.len() {
                    0 => self.notices.say("Choose what to rename first"),
                    1 => self.rename_here(paths.remove(0), tx),
                    _ => self.rename_together(tx),
                }
            }
            Command::Undo => self.take_back(true),
            Command::Redo => self.take_back(false),
            Command::SelectAll => {
                let tab = self.tab_mut();
                let view = Arc::clone(&tab.view);
                tab.choice.add(&view, 0..view.items.len());
            }
            Command::SelectNone => self.tab_mut().choice.clear(),
            Command::InvertSelection => {
                let tab = self.tab_mut();
                let view = Arc::clone(&tab.view);
                tab.choice.invert(&view);
            }
            Command::ToggleSelection => {
                let tab = self.tab_mut();
                if let Some(id) = tab.at() {
                    tab.choice.toggle(id);
                }
            }
            _ => return false,
        }
        true
    }

    fn put_on_clipboard(&mut self, cut: bool, tx: &mut Tx) {
        let paths = self.tab().targets();
        if paths.is_empty() {
            return;
        }
        self.notices.say(on_clipboard(&paths, cut));
        self.note_copied(&paths, cut);
        self.files.copies += 1;
        tx.copy_formats(clipboard::offer(&paths, cut));
        self.underway.cut = if cut {
            paths.into_iter().collect()
        } else {
            HashSet::default()
        };
    }

    /// Pastes files that any app copied, else a picture or text as a file.
    fn paste(&mut self, tx: &mut Tx) {
        let place = self.paste_place();
        clipboard::read(tx, move |app: &mut Self, found| match found {
            Files::Some { paths, cut } => {
                if cut {
                    app.underway.cut.clear();
                    app.forget_cut(&paths);
                }
                // What becomes of them is told next.
                app.notices.take_back(&on_clipboard(&paths, cut));
                let into = place.for_files(&paths);
                app.transfer(paths, into, cut, Conflict::Ask);
            }
            Files::Bytes { kind, bytes } => {
                if let Some(name) = maia_ops::paste::name(&kind, &bytes) {
                    let task = Task::Paste {
                        into: place.into.clone(),
                        name: name.into(),
                        bytes: bytes.into(),
                    };
                    app.start_with(task, None, true);
                }
            }
            Files::None => app.notices.say("There is nothing to paste"),
        });
    }

    /// Where things are pasted.
    pub fn paste_place(&self) -> PastePlace {
        let tab = self.tab();
        let alone = tab
            .choice
            .marks
            .iter()
            .next()
            .filter(|_| tab.choice.marks.len() == 1);
        let folder = alone.filter(|id| tab.item(*id).is_some_and(|item| item.is_folder()));
        let shown = tab.path.clone();
        PastePlace {
            into: folder
                .and_then(|id| tab.path_of(id))
                .unwrap_or_else(|| shown.clone()),
            shown,
        }
    }

    /// Copies or moves things into a folder.
    pub fn transfer(
        &mut self,
        sources: Vec<PathBuf>,
        into: PathBuf,
        moving: bool,
        otherwise: Conflict,
    ) {
        self.order(Order {
            sources,
            into,
            how: How::Transfer { moving, otherwise },
            began: self.begins(),
            goes: Box::new(|_| {}),
        });
    }

    /// Moves `paths` to the trash.
    pub fn trash(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let what = what(&paths);
        self.pass_over(&paths);
        self.start(
            Task::Trash(paths),
            Some(format!("Moved {what} to {THE_BIN}")),
        );
    }

    /// The keyboard goes on to what comes after `gone`, which is about to go, so that one after
    /// the other can be looked at and taken away.
    pub fn pass_over(&mut self, gone: &[PathBuf]) {
        let tab = self.tab_mut();
        let ids = tab.listing.find(gone.iter().map(PathBuf::as_path));
        if tab.choice.pass_over(&tab.view, &ids) {
            tab.glance = Some(crate::tab::Glance::Cursor);
        }
    }

    fn make(&mut self, folder: bool) {
        let into = self.tab().path.clone();
        let task = if folder {
            Task::NewFolder(into, "New folder".into())
        } else {
            Task::NewFile(into, NEW_FILE.into())
        };
        self.start_with(task, None, true);
    }

    fn take_back(&mut self, undo: bool) {
        match self.next_change(!undo) {
            Some(undoing) => {
                self.start(
                    Task::Undo(undoing),
                    Some(if undo { "Undone" } else { "Done again" }.into()),
                );
            }
            None if self.jobs.stack.is_under_way() => {}
            None => self.notices.say(if undo {
                "Nothing to undo"
            } else {
                "Nothing to do again"
            }),
        }
    }
}

/// Where things are pasted.
pub struct PastePlace {
    /// The folder that is chosen alone, else the one that is shown.
    into: PathBuf,
    shown: PathBuf,
}

impl PastePlace {
    /// Where `paths` go. A folder that is still chosen after it was copied is meant to stand
    /// twice, since it can't go inside itself.
    pub fn for_files(&self, paths: &[PathBuf]) -> PathBuf {
        let is_itself = paths.contains(&self.into);
        if is_itself { &self.shown } else { &self.into }.clone()
    }
}
