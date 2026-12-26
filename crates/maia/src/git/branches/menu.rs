//! What can be done with a branch or a stash.

use maia_git::act::Op;
use maia_git::branches::{Branch, Stash};
use maia_ui::{Item, Look, icons};
use rune::{El, Tx};

use super::{BranchSheet, Line};
use crate::app::App;
use crate::dialog::News;
use crate::find::ask::{self, Ask};
use crate::git::naming::Named;
use crate::git::questions::Confirm;
use crate::popup::{Hook, Lines};

fn act(name: impl Into<String>, icon: &'static rune::Icon, danger: bool) -> Item {
    let mut item = Item::act(name);
    if let Item::Act {
        icon: sign,
        danger: is_danger,
        ..
    } = &mut item
    {
        (*sign, *is_danger) = (Some(icon), danger);
    }
    item
}

impl BranchSheet {
    /// The menu of the line `at`: everything that can be done with it.
    pub(super) fn line_menu(&self, app: &mut App, at: usize, point: Option<[f32; 2]>, tx: &mut Tx) {
        let mut lines = Lines::new();
        let Some(found) = self.found() else { return };
        match self.lines.get(at) {
            Some(Line::Local(at)) => {
                if let Some(branch) = found.local.get(*at) {
                    self.local_menu(&mut lines, branch);
                }
            }
            Some(Line::Remote(at)) => {
                if let Some(name) = found.remote.get(*at) {
                    self.remote_menu(&mut lines, name);
                }
            }
            Some(Line::Stash(at)) => {
                if let Some(stash) = found.stashes.get(*at) {
                    self.stash_menu(&mut lines, stash);
                }
            }
            _ => return,
        }
        app.open_menu(lines, point.map(Hook::Point), tx);
    }

    /// Adds a line that makes a change.
    fn change(&self, lines: &mut Lines, item: Item, op: Op, title: String) {
        let repository = self.repository.clone();
        lines.line(item, move |app: &mut App, _: &mut Tx| {
            app.change_repository(&repository, op.clone(), title.clone());
        });
    }

    /// What two branches can do with each other: compare them, and merge `name`.
    fn between(&self, lines: &mut Lines, name: &str) {
        let Some(current) = self.current().map(|it| it.name.clone()) else {
            return;
        };
        let (old, new) = (current.clone(), name.to_owned());
        lines.rule().line(
            act(format!("Compare with {current}"), &icons::COLUMNS_2, false),
            move |app: &mut App, _: &mut Tx| {
                app.close_dialog();
                app.compare_in_history(&old, &new);
            },
        );
        self.change(
            lines,
            act(format!("Merge into {current}"), &icons::GIT_MERGE, false),
            Op::Merge(name.to_owned()).on(current),
            format!("Couldn't merge {name}"),
        );
    }

    fn local_menu(&self, lines: &mut Lines, branch: &Branch) {
        let name = branch.name.clone();
        lines.head(&name);
        if !branch.is_current {
            self.change(
                lines,
                act("Switch to It", &icons::CHECK, false),
                Op::Switch(name.clone()),
                format!("Couldn't switch to {name}"),
            );
            self.between(lines, &name);
            lines.rule();
        }
        let (repository, from) = (self.repository.clone(), name.clone());
        lines.line(
            act("Rename\u{2026}", &icons::PENCIL, false),
            move |app: &mut App, tx: &mut Tx| {
                app.ask_name(&repository, Named::Branch(from.clone()), tx);
            },
        );
        if !branch.is_current {
            lines.line(
                act("Delete\u{2026}", &icons::TRASH_2, true),
                move |app: &mut App, tx: &mut Tx| {
                    if let Some(sheet) = app.dialog_as::<Self>() {
                        sheet.ask_delete(&name, tx.clock());
                    }
                },
            );
        }
    }

    fn remote_menu(&self, lines: &mut Lines, name: &str) {
        lines.head(name);
        self.change(
            lines,
            act("Check Out", &icons::CHECK, false),
            Op::Track(name.to_owned()),
            format!("Couldn't check out {name}"),
        );
        self.between(lines, name);
    }

    fn stash_menu(&self, lines: &mut Lines, stash: &Stash) {
        lines.head(&stash.name);
        self.change(
            lines,
            act("Apply", &icons::UNDO_2, false),
            Op::StashApply(stash.clone()),
            format!("Couldn't apply {}", stash.name),
        );
        self.change(
            lines,
            act("Apply and Drop", &icons::CHECK, false),
            Op::StashPop(stash.clone()),
            format!("Couldn't apply {}", stash.name),
        );
        let (repository, stash) = (self.repository.clone(), stash.clone());
        lines.rule().line(
            act("Drop\u{2026}", &icons::TRASH_2, true),
            move |app: &mut App, _: &mut Tx| {
                app.show(Confirm {
                    repository: repository.clone(),
                    question: format!("Drop {}?", stash.name),
                    about: format!(
                        "“{}” can't be brought back from Maia afterwards.",
                        stash.subject
                    ),
                    label: "Drop",
                    icon: &icons::ARCHIVE,
                    op: Op::StashDrop(stash.clone()),
                    title: format!("Couldn't drop {}", stash.name),
                });
            },
        );
    }
}

/// A branch to be deleted, and the question at the foot of the sheet.
pub(super) struct Deletes {
    name: String,
    pub(super) ask: Ask,
}

impl BranchSheet {
    /// Asks whether the branch `name` is deleted. `now` is the window's clock.
    pub(in crate::git) fn ask_delete(&mut self, name: &str, now: f64) {
        self.deletes = Some(Deletes {
            name: name.to_owned(),
            ask: Ask {
                words: format!("Delete {name}?"),
                about: "Commits that are nowhere else are asked about first.".into(),
                yes: "Delete",
                for_good: true,
                since: now,
            },
        });
    }

    /// Deletes the branch that was asked about.
    pub(super) fn delete(&mut self, app: &mut App) {
        if let Some(Deletes { name, .. }) = self.deletes.take() {
            let title = format!("Couldn't delete {name}");
            app.change_repository(&self.repository, Op::DeleteBranch(name), title);
        }
    }

    /// The question, as the foot of the sheet.
    pub(super) fn question(&self, look: &Look) -> Option<Vec<El>> {
        let asked = &self.deletes.as_ref()?.ask;
        let yes = |app: &mut App, _: &mut Tx| {
            app.in_dialog(|sheet: &mut Self, app| {
                sheet.delete(app);
                News::Some
            });
        };
        let no = |app: &mut App, _: &mut Tx| {
            if let Some(sheet) = app.dialog_as::<Self>() {
                sheet.deletes = None;
            }
        };
        Some(ask::foot(look, "branches", asked, false, yes, no))
    }
}
