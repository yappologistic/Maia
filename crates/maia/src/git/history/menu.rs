//! What can be done with a commit: gone to, branched from, made again, undone, compared.

use maia_git::Repository;
use maia_git::act::Op;
use maia_git::compare::Order;
use maia_git::history::RefKind;
use maia_ui::{Button, Dialog as Sheet, Kind, icons, style, words};
use rune::{Cx, El, Tx};

use super::History;
use crate::app::App;
use crate::ask::warns;
use crate::dialog::Dialog;
use crate::git::menus::{act, danger};
use crate::git::naming::{At, Named, short};
use crate::git::page::{history_mut, history_of};
use crate::git::questions::Confirm;
use crate::git::reader::Told;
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
        let sheet = Sheet::new(look, "reset", title)
            .icon(&icons::UNDO_2)
            .about(about)
            .width(460.0)
            .alert()
            .body([rune::col().w_full().gap(4.0).children(ways)]);
        let no = Button::new(look, "reset/no", "Cancel")
            .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
            .el();
        let answers = [
            button("files", "Discard Changes", Kind::Danger, Op::ResetFiles),
            button("branch", "Keep Changes", Kind::Main, Op::ResetBranch),
        ];
        warns(look, sheet, no, answers).el(|app: &mut App, _: &mut Tx| app.close_dialog())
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
        let about = About {
            repository,
            hash: told.hash.clone(),
            subject: told.subject.clone(),
            branch: branch.filter(|name| name != "HEAD" && !name.is_empty()),
            is_head: told.refs.iter().any(|it| it.kind == RefKind::Head),
        };
        let mut lines = Lines::new();
        lines.head(&format!("{} {}", short(&told.hash), told.subject));
        about.begin_lines(&mut lines);
        lines.rule();
        about.change_lines(&mut lines);
        lines.rule();
        mark_lines(&mut lines, id, &about.at(), marked);
        let tags = told.refs.iter().filter(|it| it.kind == RefKind::Tag);
        tags.for_each(|tag| about.tag_line(&mut lines, tag.name.clone()));
        let hash = about.hash;
        lines.rule().line(
            act("Copy Hash", &icons::COPY, false),
            move |app: &mut App, tx: &mut Tx| app.copy_hash(&hash, tx),
        );
        let under = row.map(|row| Hook::Item(format!("git/{id}/row/{row}")));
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

/// The commit a menu is about.
struct About {
    repository: Repository,
    hash: String,
    subject: String,
    /// The branch that is checked out.
    branch: Option<String>,
    /// Whether it is the commit that is checked out.
    is_head: bool,
}

impl About {
    fn at(&self) -> At {
        At {
            hash: self.hash.clone(),
            subject: self.subject.clone(),
        }
    }

    /// Makes the change `op`. `what` it does is said when it can't.
    fn change(&self, op: Op, what: &str) -> impl Fn(&mut App, &mut Tx) + use<> {
        let repository = self.repository.clone();
        let title = format!("Couldn't {what} {}", short(&self.hash));
        move |app, _| app.change_repository(&repository, op.clone(), title.clone())
    }

    /// The same on the branch the menu names, and on no other.
    fn change_here(&self, op: Op, what: &str) -> impl Fn(&mut App, &mut Tx) + use<> {
        let op = match &self.branch {
            Some(branch) => op.on(branch),
            None => op,
        };
        self.change(op, what)
    }

    /// Asks for the name of what is made at the commit.
    fn name(&self, what: fn(At) -> Named) -> impl Fn(&mut App, &mut Tx) + use<> {
        let (repository, at) = (self.repository.clone(), self.at());
        move |app, tx| app.ask_name(&repository, what(at.clone()), tx)
    }

    /// What begins at the commit.
    fn begin_lines(&self, lines: &mut Lines) {
        let sign = &icons::GIT_COMMIT_HORIZONTAL;
        lines
            .line(
                act("Check Out This Commit", sign, self.is_head),
                self.change(Op::Checkout(self.hash.clone()), "check out"),
            )
            .line(
                act("Create Branch Here\u{2026}", &icons::GIT_BRANCH, false),
                self.name(Named::BranchAt),
            )
            .line(
                act("Create Tag Here\u{2026}", &icons::TAG, false),
                self.name(Named::Tag),
            );
    }

    /// What changes the branch that is checked out.
    fn change_lines(&self, lines: &mut Lines) {
        let onto = self.branch.as_deref().unwrap_or("HEAD");
        lines
            .line(
                act(
                    format!("Cherry-Pick onto {onto}"),
                    &icons::PLUS,
                    self.is_head,
                ),
                self.change_here(Op::CherryPick(self.hash.clone()), "cherry-pick"),
            )
            .line(
                act("Revert This Commit", &icons::UNDO_2, false),
                self.change_here(Op::Revert(self.hash.clone()), "revert"),
            );
        if let Some(branch) = self.branch.clone() {
            let name = format!("Reset {branch} to Here\u{2026}");
            let (repository, at) = (self.repository.clone(), self.at());
            lines.line(
                danger(name, &icons::HISTORY, self.is_head),
                move |app: &mut App, _: &mut Tx| {
                    app.show(Reset {
                        repository: repository.clone(),
                        branch: branch.clone(),
                        at: at.clone(),
                    });
                },
            );
        }
    }

    fn tag_line(&self, lines: &mut Lines, name: String) {
        let repository = self.repository.clone();
        lines.line(
            danger(format!("Delete Tag {name}\u{2026}"), &icons::TRASH_2, false),
            move |app: &mut App, _: &mut Tx| {
                app.show(Confirm {
                    repository: repository.clone(),
                    question: format!("Delete the tag {name}?"),
                    about: "Its commit stays, but Maia can't bring the tag back.".into(),
                    label: "Delete",
                    icon: &icons::TAG,
                    op: Op::DeleteTag(name.clone()),
                    title: format!("Couldn't delete {name}"),
                });
            },
        );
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
