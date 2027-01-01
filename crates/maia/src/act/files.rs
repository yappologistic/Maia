//! Commands that change files, and the clipboard.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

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
                let Some(paths) = self.targets_to("delete") else {
                    return true;
                };
                if paths.iter().any(|path| self.engines.around.bin.holds(path)) {
                    self.ask_delete(paths);
                } else {
                    self.trash(paths);
                }
            }
            Command::DeletePermanent => {
                if let Some(paths) = self.targets_to("delete") {
                    self.ask_delete(paths);
                }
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

    /// What is chosen. Says that something has to be when nothing is, `what` being what was to
    /// be done.
    pub fn targets_to(&mut self, what: &str) -> Option<Vec<PathBuf>> {
        let paths = self.tab().targets();
        if paths.is_empty() {
            self.notices.say(format!("Choose what to {what} first"));
            return None;
        }
        Some(paths)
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
        let Some(paths) = self.targets_to("rename") else {
            return;
        };
        match <[PathBuf; 1]>::try_from(paths) {
            Ok([one]) => self.rename_here(one, tx),
            Err(_) => self.rename_together(tx),
        }
    }

    /// Copies what is chosen, each beside itself: a list can show what is in many folders.
    fn duplicate(&mut self) {
        let Some(targets) = self.targets_to("duplicate") else {
            return;
        };
        let mut beside: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for path in targets {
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
        let Some(paths) = self.targets_to(if cut { "cut" } else { "copy" }) else {
            return;
        };
        self.notices.done(on_clipboard(&paths, cut));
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
        clipboard::read(tx, move |app: &mut Self, found, tx| match found {
            Files::Some { paths, cut, theirs } => {
                // In a bin they have other names, which only the bin knows how to give back.
                let bin = &app.engines.around.bin;
                let cut = cut && !(theirs && paths.iter().any(|path| bin.holds(path)));
                if cut {
                    app.underway.cut.clear();
                    app.forget_cut(&paths);
                }
                // What becomes of them is told next.
                app.notices.take_back(&on_clipboard(&paths, cut));
                let into = place.for_files(&paths);
                // A cut is pasted once. The clipboard was looked at just now, so this is still it.
                if cut && theirs && !stay(&paths, &into) {
                    tx.copy("");
                }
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
        self.underway.named_last = None;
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

/// Whether a move of `paths` into `into` is refused as there is nowhere to go.
fn stay(paths: &[PathBuf], into: &Path) -> bool {
    paths.iter().any(|path| into.starts_with(path)) || paths.iter().all(|path| above(path) == into)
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
