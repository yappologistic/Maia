//! What is done with changes: staged, unstaged, given up, settled, committed.

use std::path::{Path, is_separator};

use maia_base::words::THE_BIN;
use maia_base::{bin, the_bin};
use maia_git::Repository;
use maia_git::act::{Discard, Op, Side};
use maia_git::changed::Change;
use maia_git::work::{List, Page};
use maia_ui::icons;
use rune::Tx;

use super::Changes;
use crate::app::App;
use crate::git::page::changes_mut;
use crate::git::questions::Confirm;
use crate::git::reader::{act, danger};
use crate::panels::Id;
use crate::popup::Lines;
use crate::tab::Moment;

/// What the person wants done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// The file in this place of a list goes to the other list.
    Move(List, usize),
    /// Everything does.
    MoveAll(List),
    /// A hunk of the open file does, or the lines picked in it.
    MoveHunk(usize),
    /// The change of a file is given up.
    Discard(usize),
    /// A conflict of the open file is settled.
    Settle(usize, Side),
    /// A commit is made.
    Commit,
    /// What was stopped goes on, leaves this commit out, or is given up.
    Continue,
    Skip,
    Abort,
}

impl Changes {
    /// The change that a deed comes to, and what heads the trouble if there is any.
    fn op(&self, deed: Deed) -> Option<(Op, String)> {
        let named = |what: &str, list, at| {
            let file = self.file(list, at)?;
            Some(format!("Couldn't {what} {}", file.shown()))
        };
        let way = |list| match list {
            List::Staged => "unstage",
            List::Unstaged => "stage",
        };
        Some(match deed {
            Deed::Move(list, at) => {
                let op = Page::move_file(list, self.file(list, at)?);
                (op, named(way(list), list, at)?)
            }
            Deed::MoveAll(List::Staged) => (Op::UnstageAll, "Couldn't unstage".into()),
            Deed::MoveAll(List::Unstaged) => (Op::StageAll, "Couldn't stage".into()),
            Deed::MoveHunk(hunk) => {
                let (list, path) = self.at.as_ref()?;
                let op = self.page.move_hunk(*list, path, hunk)?;
                (op, format!("Couldn't {} these lines", way(*list)))
            }
            Deed::Discard(at) => {
                let discard = Discard::of(self.file(List::Unstaged, at)?)?;
                (Op::Discard(discard), named("discard", List::Unstaged, at)?)
            }
            Deed::Settle(at, side) => {
                let (_, path) = self.at.as_ref()?;
                let op = self.page.settle(path, at, side)?;
                (op, "Couldn't settle this conflict".into())
            }
            Deed::Commit => {
                self.can_commit().ok()?;
                let title = if self.page.draft.is_amending() {
                    "Couldn't amend"
                } else {
                    "Couldn't commit"
                };
                (self.page.draft.commit(), title.into())
            }
            Deed::Continue => (Op::Continue, "Couldn't continue".into()),
            Deed::Skip => (Op::Skip, "Couldn't skip this commit".into()),
            Deed::Abort => (Op::Abort, "Couldn't stop".into()),
        })
    }

    /// Whether some file is in conflict.
    pub(super) fn is_in_conflict(&self) -> bool {
        self.page.work().is_some_and(|work| work.in_conflict() > 0)
    }

    /// Whether a commit can be made, or what it waits for.
    pub(super) fn can_commit(&self) -> Result<(), &'static str> {
        let has_staged = self.page.work().is_some_and(|work| !work.staged.is_empty());
        if self.is_in_conflict() {
            Err("Settle what is in conflict first")
        } else if self.page.draft.summary.trim().is_empty() {
            Err("Write a summary first")
        } else if !has_staged && !self.page.draft.is_amending() {
            Err("Stage something first")
        } else {
            Ok(())
        }
    }

    /// What asks before a deed that loses something.
    fn question(&self, deed: Deed) -> Option<Confirm> {
        let (op, title) = self.op(deed)?;
        let (question, about, label, icon) = match deed {
            Deed::Discard(at) => {
                let discard = Discard::of(self.file(List::Unstaged, at)?)?;
                let is_untracked = discard.is_untracked();
                let name = self.file(List::Unstaged, at)?.shown();
                let name = name.trim_end_matches(is_separator);
                (
                    if is_untracked {
                        format!("Move {name} to {THE_BIN}?")
                    } else {
                        format!("Discard the changes to {name}?")
                    },
                    if is_untracked {
                        concat!(
                            "git does not know it yet. You can bring it back from ",
                            the_bin!(),
                            "."
                        )
                    } else {
                        "They are kept in a stash, so you can bring them back."
                    },
                    if is_untracked {
                        concat!("Move to ", bin!())
                    } else {
                        "Discard Changes"
                    },
                    if is_untracked {
                        &icons::TRASH_2
                    } else {
                        &icons::UNDO_2
                    },
                )
            }
            Deed::Abort => {
                let doing = self.page.work()?.doing?;
                (
                    format!("Stop {}?", doing.label().to_lowercase()),
                    "Everything goes back to how it was before. What you settled or changed since is \
                     lost.",
                    "Stop and Go Back",
                    &icons::UNDO_2,
                )
            }
            Deed::Skip => (
                "Skip this commit?".into(),
                "It is left out, and what you settled of it so far is lost.",
                "Skip Commit",
                &icons::UNDO_2,
            ),
            _ => return None,
        };
        Some(Confirm {
            repository: self.repository.clone(),
            question,
            about: about.into(),
            label,
            icon,
            op,
            title,
        })
    }
}

/// What a deed takes.
pub(super) enum Wanted {
    /// Nothing can be done.
    Nothing,
    /// The person has to do something else first.
    Say(&'static str),
    /// To ask first.
    Ask(Confirm),
    /// A change, and what heads the trouble if there is any.
    Change(Repository, Op, String),
}

impl Changes {
    /// What `deed` takes now.
    pub(super) fn wanted(&self, deed: Deed) -> Wanted {
        if let Some(question) = self.question(deed) {
            return Wanted::Ask(question);
        }
        if deed == Deed::Commit
            && let Err(why) = self.can_commit()
        {
            return Wanted::Say(why);
        }
        match self.op(deed) {
            Some((op, title)) => Wanted::Change(self.repository.clone(), op, title),
            None => Wanted::Nothing,
        }
    }

    /// The menu of the file at `at` of a list.
    pub(super) fn file_lines(&mut self, id: Id, list: List, at: usize) -> Lines {
        let mut lines = Lines::new();
        let Some(file) = self.file(list, at).cloned() else {
            return lines;
        };
        self.open(Some((list, file.path.clone())));
        let path = self.repository.root().join(&file.path);
        let can_discard = list == List::Unstaged && Discard::of(&file).is_some();
        let is_gone = file.change == Change::Deleted;
        let (open, seen, of) = (path.clone(), path.clone(), path.clone());
        let (moved, given_up) = (file.path.clone(), file.path);
        let (name, icon) = match list {
            List::Staged => ("Unstage", &icons::MINUS),
            List::Unstaged => ("Stage", &icons::PLUS),
        };
        lines
            .line(act(name, icon, false), move |app: &mut App, _: &mut Tx| {
                app.do_with_file(id, list, &moved, |at| Deed::Move(list, at));
            })
            .line(
                danger("Discard Changes\u{2026}", &icons::UNDO_2, !can_discard),
                move |app: &mut App, _: &mut Tx| {
                    app.do_with_file(id, list, &given_up, Deed::Discard);
                },
            )
            .rule()
            .line(
                act("Open", &icons::EXTERNAL_LINK, is_gone),
                move |app: &mut App, _: &mut Tx| app.open_files(vec![open.clone()]),
            )
            .line(
                act("Show in Folder", &icons::FOLDER_OPEN, is_gone),
                move |app: &mut App, _: &mut Tx| {
                    let folder = seen.parent().unwrap_or(&seen).to_owned();
                    app.go(id, Moment::at(folder, seen.clone()));
                },
            )
            .line(
                act("File History", &icons::HISTORY, false),
                move |app: &mut App, _: &mut Tx| app.show_file_history(&of),
            )
            .rule()
            .line(
                act("Copy Path", &icons::LINK, false),
                move |app: &mut App, tx: &mut Tx| {
                    app.copy_path(&path, false, tx);
                },
            );
        lines
    }
}

impl App {
    /// Does what a deed takes, or asks for it.
    pub(super) fn do_wanted(&mut self, wanted: Wanted) {
        match wanted {
            Wanted::Nothing => {}
            Wanted::Say(why) => self.notices.complain(why),
            Wanted::Ask(question) => self.show(question),
            Wanted::Change(repository, op, title) => {
                self.change_repository(&repository, op, title);
            }
        }
    }

    /// Does `deed` on the page of the panel `id`, or asks first.
    pub(in crate::git) fn do_with_changes(&mut self, id: Id, deed: Deed) {
        if let Some(changes) = changes_mut(self, id) {
            let wanted = changes.wanted(deed);
            self.do_wanted(wanted);
        }
    }

    /// The same for a file by its path: while a menu was open the list may have changed.
    fn do_with_file(&mut self, id: Id, list: List, path: &Path, deed: impl Fn(usize) -> Deed) {
        let changes = changes_mut(self, id);
        let files = changes.and_then(|it| Some(it.page.work()?.list(list)));
        let at = files.and_then(|files| files.iter().position(|file| file.path == path));
        if let Some(at) = at {
            self.do_with_changes(id, deed(at));
        }
    }

    /// The menu of the file at `at` of a list, where the pointer pressed.
    pub(super) fn work_file_menu(&mut self, id: Id, list: List, at: usize, tx: &mut Tx) {
        if let Some(changes) = changes_mut(self, id) {
            let lines = changes.file_lines(id, list, at);
            self.open_menu(lines, None, tx);
        }
    }
}
