//! What is asked before a change that is not saved would be lost.

use std::time::Instant;

use maia_text::edit::{Anyway, Doubt};
use maia_ui::{Button, Dialog as Sheet, Kind, icons};
use rune::{Cx, El, Tx};

use super::Editing;
use crate::app::App;
use crate::ask::Ask;
use crate::dialog::Dialog;
use crate::inspect::turn::Inspector;
use crate::panels::Id;
use crate::quit::LOOK;

/// What a question is about.
enum Asks {
    /// Ending an edit whose changes are not saved.
    Leave,
    /// Saving in spite of a doubt.
    Save(Doubt),
}

/// A question about one edit, which is known by the number of its preview.
struct Question {
    serial: u64,
    name: String,
    asks: Asks,
    /// Whether one can go back to the edit.
    can_return: bool,
}

/// Closing the window while something is not saved.
struct Quit {
    names: Vec<String>,
}

impl Question {
    fn words(&self) -> (String, String) {
        let name = &self.name;
        match self.asks {
            Asks::Leave => (
                format!("Save the changes to “{name}”?"),
                "They are lost if you don't.".to_owned(),
            ),
            Asks::Save(Doubt::Changed) => (
                format!("“{name}” has changed on the disk"),
                "Something else wrote it since you began. Save over the newer file, or load it again and lose your changes.".to_owned(),
            ),
            Asks::Save(Doubt::Owner) => (
                format!("Save “{name}” as your own file?"),
                "It belongs to someone else, and would belong to you afterwards.".to_owned(),
            ),
            Asks::Save(Doubt::OtherNames) => (
                format!("Save “{name}” under this name only?"),
                "The file has other names (hard links), which would keep the old text.".to_owned(),
            ),
        }
    }
}

impl Dialog for Question {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let (title, about) = self.words();
        let (no, yes) = match self.asks {
            Asks::Leave => ("Don't Save", "Save"),
            Asks::Save(Doubt::Changed) => ("Load Again", "Save Over It"),
            Asks::Save(_) => ("Cancel", "Save Anyway"),
        };
        let is_plain = matches!(self.asks, Asks::Leave);
        let button = |key: &str, label: &str, kind, says_yes: bool| {
            Button::new(look, key, label)
                .kind(kind)
                .on_press(move |app: &mut App, _: &mut Tx| app.answer_edit(says_yes))
                .el()
        };
        let back = self.can_return && is_plain;
        let back = back.then(|| {
            Button::new(look, "edit/back", "Cancel")
                .kind(Kind::Plain)
                .on_press(|app: &mut App, _: &mut Tx| app.go_back_to_edit())
                .el()
        });
        let foot = back.into_iter().chain([
            button("edit/no", no, Kind::Quiet, false),
            button("edit/yes", yes, Kind::Main, true),
        ]);
        Sheet::new(look, "edit", title)
            .icon(&icons::PENCIL)
            .about(about)
            .width(440.0)
            .alert()
            .foot(foot)
            .el(|app: &mut App, _: &mut Tx| app.go_back_to_edit())
    }
}

impl Dialog for Quit {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let title = match self.names.as_slice() {
            [one] => format!("“{one}” has changes not saved"),
            many => format!("{} files have changes not saved", many.len()),
        };
        Sheet::new(look, "quit", title)
            .icon(&icons::PENCIL)
            .about("They are lost if you quit without saving.")
            .width(440.0)
            .alert()
            .foot([
                Button::new(look, "quit/back", "Cancel")
                    .kind(Kind::Plain)
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "quit/no", "Quit Without Saving")
                    .on_press(|app: &mut App, tx: &mut Tx| {
                        app.close_dialog();
                        app.inspect.may_quit = true;
                        tx.request_quit();
                    })
                    .el(),
                Button::new(look, "quit/yes", "Save and Quit")
                    .kind(Kind::Main)
                    .on_press(|app: &mut App, _: &mut Tx| {
                        app.close_dialog();
                        app.save_all_edits();
                    })
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}

impl App {
    /// Asks what becomes of the changes when an edit ends.
    pub(super) fn ask_to_leave(&mut self, serial: u64, name: String) {
        self.show_over(Question {
            can_return: self.home_of_edit(serial).is_some(),
            serial,
            name,
            asks: Asks::Leave,
        });
    }

    /// Asks whether a file is saved in spite of `doubt`.
    pub(super) fn ask_to_save(&mut self, serial: u64, name: &str, doubt: Doubt) {
        self.show_over(Question {
            can_return: self.home_of_edit(serial).is_some(),
            serial,
            name: name.to_owned(),
            asks: Asks::Save(doubt),
        });
    }

    /// The panel that an edit is or was in, as long as that is open.
    fn home_of_edit(&self, serial: u64) -> Option<Id> {
        let is_it = |it: &Inspector| it.now.as_ref().is_some_and(|now| now.serial == serial);
        let open = self.inspect.open.iter().find(|(_, it)| is_it(it));
        let stray = || self.inspect.strays.iter().find(|(_, it)| is_it(it));
        let id = open.map(|(id, _)| *id).or_else(|| stray().map(|it| it.0))?;
        self.panels.iter().any(|panel| panel.id == id).then_some(id)
    }

    /// Lends an edit to `with`, wherever it is.
    fn with_edit(&mut self, serial: u64, with: impl FnOnce(&mut Editing, &mut Self)) {
        let is_it = |it: &Inspector| it.now.as_ref().is_some_and(|now| now.serial == serial);
        let open = self.inspect.open.iter().find(|(_, it)| is_it(it));
        if let Some(id) = open.map(|(id, _)| *id) {
            return self.with_editing(id, with);
        }
        let strays = &mut self.inspect.strays;
        let Some(at) = strays.iter().position(|(_, it)| is_it(it)) else {
            return;
        };
        let (id, mut stray) = strays.remove(at);
        let show = stray.now.as_mut().and_then(|now| now.show.as_mut());
        if let Some(editing) = show.and_then(|show| show.as_a_mut::<Editing>()) {
            with(editing, self);
        }
        self.inspect.strays.push((id, stray));
    }

    fn answer_edit(&mut self, says_yes: bool) {
        let Some(question) = self.dialog_as::<Question>() else {
            return;
        };
        let serial = question.serial;
        let leaves = matches!(question.asks, Asks::Leave);
        let loads = matches!(question.asks, Asks::Save(Doubt::Changed));
        self.close_dialog();
        self.with_edit(serial, |editing, app| {
            if says_yes {
                editing.ends |= leaves;
                let anyway = if leaves { Anyway::No } else { Anyway::Yes };
                editing.save(app, anyway);
            } else if leaves || loads {
                editing.is_over = true;
            }
        });
    }

    /// Nothing is done: the edit goes on, and its panel opens again if it was closed.
    fn go_back_to_edit(&mut self) {
        let Some(serial) = self.dialog_as::<Question>().map(|it| it.serial) else {
            return;
        };
        let Some(id) = self.home_of_edit(serial) else {
            // There is nowhere to go back to: it has to be answered.
            return;
        };
        self.close_dialog();
        let strays = &mut self.inspect.strays;
        let is_it = |it: &Inspector| it.now.as_ref().is_some_and(|now| now.serial == serial);
        if let Some(at) = strays.iter().position(|(_, it)| is_it(it)) {
            let (_, inspector) = strays.remove(at);
            self.inspect.open.insert(id, inspector);
            if let Some(panel) = self.panels.get_mut(id) {
                panel.inspector = true;
            }
        }
        self.inspect.focus = Some(id);
        let key = self.key_in_show(id, "edit");
        self.inspect.then(move |tx| tx.focus_when_shown(key, false));
    }

    /// Asks about edits whose panel was closed, one after the other, and lets go of those that
    /// are over.
    pub(in crate::inspect) fn poll_strays(&mut self) -> bool {
        let mut changed = false;
        for (id, mut stray) in std::mem::take(&mut self.inspect.strays) {
            let Some(now) = &mut stray.now else {
                continue;
            };
            let serial = now.serial;
            let show = now.show.as_mut();
            let Some(editing) = show.and_then(|show| show.as_a_mut::<Editing>()) else {
                continue;
            };
            changed |= editing.take_saved(self, serial);
            let asks = self.over.dialog.is_none() && !editing.is_saving();
            if !editing.is_unsaved() && !editing.is_saving() {
                changed = true;
                continue;
            }
            let name = asks.then(|| editing.name());
            self.inspect.strays.push((id, stray));
            if let Some(name) = name {
                self.ask_to_leave(serial, name);
                changed = true;
            }
        }
        if self.inspect.quits && self.edits_that(Editing::is_saving).next().is_none() {
            self.inspect.quits = false;
            // What was typed meanwhile is asked about then.
            self.inspect.then(Tx::request_quit);
        }
        changed
    }

    /// All edits, whether their panel is open or not, by the numbers of their previews.
    fn edits(&self) -> impl Iterator<Item = (u64, &Editing)> {
        let strays = self.inspect.strays.iter().map(|(_, it)| it);
        let all = self.inspect.open.values().chain(strays);
        all.filter_map(|it| {
            let now = it.now.as_ref()?;
            Some((now.serial, now.show.as_deref()?.as_a::<Editing>()?))
        })
    }

    fn edits_that(&self, are: impl Fn(&Editing) -> bool) -> impl Iterator<Item = (u64, String)> {
        let all = self.edits().filter(move |(_, editing)| are(editing));
        all.map(|(serial, editing)| (serial, editing.name()))
    }

    fn save_all_edits(&mut self) {
        self.inspect.quits = true;
        let all: Vec<_> = self.edits_that(Editing::is_unsaved).collect();
        for (serial, _) in all {
            self.with_edit(serial, |editing, app| editing.save(app, Anyway::No));
        }
    }

    /// Whether the window may close now. What becomes of a change that is not saved is asked. One
    /// that is being saved is waited for: it could still fail, and then the person is told.
    pub(crate) fn edits_let_quit(&mut self) -> bool {
        let unsaved: Vec<_> = self.edits_that(Editing::is_unsaved).collect();
        if !unsaved.is_empty() {
            if self.dialog_ref::<Quit>().is_none() {
                let names = unsaved.into_iter().map(|(_, name)| name).collect();
                self.show_over(Quit { names });
            }
            return false;
        }
        let Some((_, name)) = self.edits_that(Editing::is_saving).next() else {
            return true;
        };
        self.inspect.quits = !self.inspect.quits;
        // Asked for twice, it takes too long for the person.
        if !self.inspect.quits {
            let title = format!("“{name}” is still being saved");
            let about = "Its disk has not answered yet. The change may be lost if you quit now.";
            self.show_over(
                Ask::new(&icons::PENCIL, title, about)
                    .answer("Quit Anyway", |app, tx| {
                        app.inspect.may_quit = true;
                        tx.request_quit();
                    })
                    .answer("Quit When Saved", |app, _| app.inspect.quits = true),
            );
        }
        false
    }

    /// Whether a file is being saved.
    #[cfg(any(test, feature = "pictures"))]
    pub(in crate::inspect) fn saves_edits(&self) -> bool {
        self.edits_that(Editing::is_saving).next().is_some()
    }

    /// Waits until the files that are being saved are written, but not after `end`.
    pub(crate) fn finish_saves(&mut self, end: Instant) {
        loop {
            let saving: Vec<_> = self.edits_that(Editing::is_saving).collect();
            if saving.is_empty() || Instant::now() >= end {
                return;
            }
            for (serial, _) in saving {
                self.with_edit(serial, |editing, app| {
                    editing.take_saved(app, serial);
                });
            }
            std::thread::sleep(LOOK);
        }
    }
}
