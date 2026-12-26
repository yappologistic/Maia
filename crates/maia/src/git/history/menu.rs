//! What can be done with a commit: gone to, branched from, made again, undone, compared.

use maia_git::Repository;
use maia_git::act::Op;
use maia_git::compare::Order;
use maia_git::history::RefKind;
use maia_ui::{Button, Dialog as Sheet, Kind, icons, style, words};
use rune::{Cx, El, Tx};

use super::History;
use crate::app::App;
use crate::dialog::Dialog;
use crate::git::naming::{At, Named, short};
use crate::git::page::{history_mut, history_of};
use crate::git::reader::{Told, act, danger};
use crate::panels::Id;
use crate::popup::{Hook, Lines};

/// Asks what becomes of the files when a branch moves to a commit.
pub struct Reset {
    pub repository: Repository,
    pub branch: String,
    pub at: At,
}

impl Reset {
    fn go(app: &mut App, op: fn(String) -> Op) {
        let Some(it) = app.dialog_as::<Self>() else {
            return;
        };
        let (repository, hash) = (it.repository.clone(), it.at.hash.clone());
        let title = format!("Couldn't reset {}", it.branch);
        let op = op(hash).on(it.branch.clone());
        app.close_dialog();
        app.change_repository(&repository, op, title);
    }
}

impl Dialog for Reset {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let Self { branch, at, .. } = self;
        let title = format!("Reset {branch} to {}?", short(&at.hash));
        let about = format!("The commits after “{}” leave {branch}.", at.subject);
        let ways = [
            "Keep Changes leaves every file as it is now.",
            "Discard Changes puts the files back too, and keeps what was not committed in a stash.",
        ];
        let ways = ways.map(|way| words(way, style::TEXT, look.colors.ink).w_full());
        let button = |key: &str, name: &str, kind, op: fn(String) -> Op| {
            Button::new(look, format!("reset/{key}"), name)
                .kind(kind)
                .on_press(move |app: &mut App, _: &mut Tx| Self::go(app, op))
                .el()
        };
        Sheet::new(look, "reset", title)
            .icon(&icons::UNDO_2)
            .about(about)
            .width(460.0)
            .alert()
            .body([rune::col().w_full().gap(4.0).children(ways)])
            .foot([
                Button::new(look, "reset/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                button("files", "Discard Changes", Kind::Danger, Op::ResetFiles),
                button("branch", "Keep Changes", Kind::Main, Op::ResetBranch),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}

impl History {
    fn mark(&mut self, at: Option<At>) {
        self.marked = at;
        self.version += 1;
    }
}

impl App {
    /// The menu of the commit in the row `row`.
    pub(super) fn commit_menu_at(&mut self, id: Id, row: usize, tx: &mut Tx) {
        let told = history_mut(self, id).and_then(|history| history.told_at(row));
        let of = history_of(self, id).map(|it| (it.repository.clone(), it.marked.clone()));
        if let Some((told, (repository, marked))) = told.zip(of) {
            self.menu_of_commit((id, None), &told, (repository, marked), tx);
        }
    }

    /// The same for a history that is lent out of its page.
    pub(in crate::git) fn open_commit_menu(
        &mut self,
        id: Id,
        history: &History,
        row: usize,
        told: &Told,
        tx: &mut Tx,
    ) {
        let (repository, marked) = (history.repository.clone(), history.marked.clone());
        self.menu_of_commit((id, Some(row)), told, (repository, marked), tx);
    }

    /// `row` is where it opens; without one it opens where the pointer pressed.
    fn menu_of_commit(
        &mut self,
        (id, row): (Id, Option<usize>),
        told: &Told,
        (repository, marked): (Repository, Option<At>),
        tx: &mut Tx,
    ) {
        let tab = self.tab_of(id);
        let branch = tab.and_then(|tab| Some(tab.status()?.branch().to_owned()));
        let branch = branch.filter(|name| name != "HEAD" && !name.is_empty());
        let is_head = told.refs.iter().any(|it| it.kind == RefKind::Head);
        let hash = told.hash.clone();
        let of = At {
            hash: hash.clone(),
            subject: told.subject.clone(),
        };
        let mut lines = Lines::new();
        let change = |op: fn(String) -> Op, what: &'static str| {
            let (repository, hash) = (repository.clone(), hash.clone());
            move |app: &mut App, _: &mut Tx| {
                let title = format!("Couldn't {what} {}", short(&hash));
                app.change_repository(&repository, op(hash.clone()), title);
            }
        };
        // These name the branch, so they are for that one and no other.
        let change_here = |op: fn(String) -> Op, what: &'static str| {
            let (repository, hash, branch) = (repository.clone(), hash.clone(), branch.clone());
            move |app: &mut App, _: &mut Tx| {
                let title = format!("Couldn't {what} {}", short(&hash));
                let op = op(hash.clone());
                let op = match &branch {
                    Some(branch) => op.on(branch),
                    None => op,
                };
                app.change_repository(&repository, op, title);
            }
        };
        let name = |what: fn(At) -> Named| {
            let (repository, of) = (repository.clone(), of.clone());
            move |app: &mut App, tx: &mut Tx| app.ask_name(&repository, what(of.clone()), tx)
        };
        let onto = branch.as_deref().unwrap_or("HEAD");
        lines
            .head(&format!("{} {}", short(&hash), told.subject))
            .line(
                act(
                    "Check Out This Commit",
                    &icons::GIT_COMMIT_HORIZONTAL,
                    is_head,
                ),
                change(Op::Checkout, "check out"),
            )
            .line(
                act("Create Branch Here\u{2026}", &icons::GIT_BRANCH, false),
                name(Named::BranchAt),
            )
            .line(
                act("Create Tag Here\u{2026}", &icons::TAG, false),
                name(Named::Tag),
            )
            .rule()
            .line(
                act(format!("Cherry-Pick onto {onto}"), &icons::PLUS, is_head),
                change_here(Op::CherryPick, "cherry-pick"),
            )
            .line(
                act("Revert This Commit", &icons::UNDO_2, false),
                change_here(Op::Revert, "revert"),
            );
        if let Some(branch) = branch {
            let (repository, at) = (repository.clone(), of.clone());
            lines.line(
                danger(
                    format!("Reset {branch} to Here\u{2026}"),
                    &icons::HISTORY,
                    is_head,
                ),
                move |app: &mut App, _: &mut Tx| {
                    app.show(Reset {
                        repository: repository.clone(),
                        branch: branch.clone(),
                        at: at.clone(),
                    });
                },
            );
        }
        lines.rule();
        mark_lines(&mut lines, id, &of, marked);
        let tags = told.refs.iter().filter(|it| it.kind == RefKind::Tag);
        for tag in tags {
            let (repository, name) = (repository.clone(), tag.name.clone());
            lines.line(
                danger(format!("Delete Tag {name}"), &icons::TRASH_2, false),
                move |app: &mut App, _: &mut Tx| {
                    let title = format!("Couldn't delete {name}");
                    app.change_repository(&repository, Op::DeleteTag(name.clone()), title);
                },
            );
        }
        lines.rule().line(
            act("Copy Hash", &icons::COPY, false),
            move |app: &mut App, tx: &mut Tx| app.copy_hash(&hash, tx),
        );
        let under = row.map(|row| Hook::Under(format!("git/{id}/row/{row}")));
        self.open_menu(lines, under, tx);
    }

    /// The menu above the reader.
    pub(in crate::git) fn shown_commit_menu(&mut self, id: Id, tx: &mut Tx) {
        let shown = history_of(self, id).and_then(|history| {
            let told = history.reader.as_ref()?.told()?.clone();
            Some((told, history.repository.clone(), history.marked.clone()))
        });
        if let Some((told, repository, marked)) = shown {
            self.menu_of_commit((id, None), &told, (repository, marked), tx);
        }
    }
}

/// To compare two commits one is marked, and then the other chosen.
fn mark_lines(lines: &mut Lines, id: Id, of: &At, marked: Option<At>) {
    let is_marked = marked.as_ref().is_some_and(|it| it.hash == of.hash);
    if let Some(marked) = marked.filter(|_| !is_marked) {
        let (old, new) = (marked.hash.clone(), of.hash.clone());
        lines.line(
            act(
                format!("Compare with {}", short(&marked.hash)),
                &icons::COLUMNS_2,
                false,
            ),
            move |app: &mut App, _: &mut Tx| {
                if let Some(history) = history_mut(app, id) {
                    let names = (short(&old).to_owned(), short(&new).to_owned());
                    history.compare(&names.0, &names.1, Order::OlderFirst);
                }
            },
        );
    }
    let of = of.clone();
    let name = if is_marked {
        "Unmark"
    } else {
        "Mark for Comparison"
    };
    lines.line(
        act(name, &icons::STAR, false),
        move |app: &mut App, _: &mut Tx| {
            let Some(history) = history_mut(app, id) else {
                return;
            };
            history.mark((!is_marked).then(|| of.clone()));
            if !is_marked {
                let words = format!(
                    "Marked {}. Choose Compare in the menu of another commit",
                    short(&of.hash)
                );
                app.notices.say(words);
            }
        },
    );
}
