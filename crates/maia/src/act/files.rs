//! Commands that change files, and the clipboard.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use maia_base::paths::above;
use maia_base::words::THE_BIN;
use maia_config::Command;
use maia_ops::undo::Kind;
use maia_ops::{Conflict, Task};
use rune::Tx;

use crate::app::App;
use crate::clipboard::{self, Files};
use crate::files::{How, NEW_FILE, Order, choose_next_part, on_clipboard, what};
use crate::tab::Glance;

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
            Command::Duplicate => self.duplicate(),
            Command::NewFolder => self.make(true),
            Command::NewFile => self.make(false),
            Command::Rename => self.rename(tx),
            Command::Undo => self.take_back(true),
            Command::Redo => self.take_back(false),
            Command::SelectAll => self.tab_mut().choose_all(),
            Command::SelectNone => self.tab_mut().choice.clear(),
            Command::InvertSelection => self.tab_mut().invert(),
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

    /// Begins a rename. While one goes on it is the next part of the name that is chosen.
    fn rename(&mut self, tx: &mut Tx) {
        if let Some(rename) = &mut self.underway.rename {
            return choose_next_part(&mut rename.edit);
        }
        let tab = self.tab_mut();
        if let Some(found) = tab.found() {
            tab.choice.only(found);
        }
        let mut paths = self.tab().targets();
        match paths.len() {
            0 => self.notices.say("Choose what to rename first"),
            1 => self.rename_here(paths.remove(0), tx),
            _ => self.rename_together(tx),
        }
    }

    /// Copies what is chosen, each beside itself: a list can show what is in many folders.
    fn duplicate(&mut self) {
        let mut beside: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for path in self.tab().targets() {
            beside
                .entry(above(&path).to_owned())
                .or_default()
                .push(path);
        }
        for (into, paths) in beside {
            self.transfer(paths, into, false, Conflict::KeepBoth);
        }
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
            tab.glance = Some(Glance::Cursor);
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
                let change = &undoing.change;
                let done = if undo { "Undid" } else { "Redid" };
                let done = format!("{done} “{}”", change.label);
                if let (Kind::Trashed(paths), false) = (&change.kind, undo) {
                    self.pass_over(paths);
                }
                self.start(Task::Undo(undoing), Some(done));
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
