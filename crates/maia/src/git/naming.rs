//! Names for what is new in a repository: a branch, a tag, or another name for a branch.

use maia_git::Repository;
use maia_git::act::Op;
use maia_ui::{Button, Dialog as Sheet, Kind, TextField, icons, style, words};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};

use crate::app::App;
use crate::dialog::{self, Dialog, News};

/// The key of the field of the name.
const NAME: &str = "naming/name";

/// What gets a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Named {
    /// A new branch at HEAD, which is switched to.
    BranchHere {
        /// The branch HEAD is on.
        from: String,
    },
    /// A new branch at a commit.
    BranchAt(At),
    /// A new tag at a commit.
    Tag(At),
    /// A branch that has this name now.
    Branch(String),
}

/// A commit that something is put on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    /// Its full name.
    pub hash: String,
    /// The first line of its message.
    pub subject: String,
}

impl At {
    fn shown(&self) -> String {
        format!("{} {}", short(&self.hash), self.subject)
    }
}

/// The first digits of a commit's name.
pub fn short(hash: &str) -> &str {
    hash.get(..7).unwrap_or(hash)
}

/// Asks for a name.
struct Naming {
    repository: Repository,
    what: Named,
    name: TextEdit,
    message: TextEdit,
}

/// What git takes for no name, said as it is typed.
fn wrong(name: &str) -> Option<&'static str> {
    let has = |signs: &[char]| name.contains(signs);
    if name.contains(char::is_whitespace) {
        Some("A name has no spaces.")
    } else if has(&['~', '^', ':', '?', '*', '[', '\\']) || name.contains("@{") {
        Some("A name has none of ~ ^ : ? * [ \\ @{.")
    } else if name.starts_with(['-', '/', '.']) || name.ends_with(['/', '.']) {
        Some("A name neither begins nor ends with a dot or a slash, nor begins with a dash.")
    } else if name.contains("..") || name.contains("//") || name.strip_suffix(".lock").is_some() {
        Some("A name has no two dots or slashes in a row, and does not end in .lock.")
    } else {
        None
    }
}

impl Naming {
    /// The change this comes to. `switches` goes to a new branch too.
    fn op(&self, switches: bool) -> Option<(Op, String)> {
        let name = self.name.text.trim().to_owned();
        if name.is_empty() || wrong(&name).is_some() {
            return None;
        }
        let title = match self.what {
            Named::Branch(_) => format!("Couldn't rename to {name}"),
            Named::Tag(_) => format!("Couldn't tag {name}"),
            _ => format!("Couldn't create {name}"),
        };
        let op = match &self.what {
            Named::BranchHere { .. } => Op::Create(name),
            Named::BranchAt(at) => Op::Branch {
                name,
                at: at.hash.clone(),
                switch: switches,
            },
            Named::Tag(at) => Op::Tag {
                name,
                at: at.hash.clone(),
                message: self.message.text.trim().to_owned(),
            },
            Named::Branch(from) if *from == name => return None,
            Named::Branch(from) => Op::RenameBranch {
                from: from.clone(),
                to: name,
            },
        };
        Some((op, title))
    }
}

fn done(app: &mut App, switches: bool) {
    let Some(it) = app.dialog_as::<Naming>() else {
        return;
    };
    let Some((op, title)) = it.op(switches) else {
        return;
    };
    let repository = it.repository.clone();
    app.close_dialog();
    app.change_repository(&repository, op, title);
}

impl Dialog for Naming {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let (title, about, label, icon) = match &self.what {
            Named::BranchHere { from } => (
                "New branch",
                format!("It starts where {from} is, and is switched to."),
                "Create",
                &icons::GIT_BRANCH,
            ),
            Named::BranchAt(at) => ("New branch", at.shown(), "Create", &icons::GIT_BRANCH),
            Named::Tag(at) => ("New tag", at.shown(), "Create", &icons::TAG),
            Named::Branch(name) => ("Rename branch", name.clone(), "Rename", &icons::PENCIL),
        };
        let trouble = wrong(self.name.text.trim());
        let field = TextField::new(look, NAME, &self.name, "Name")
            .wrong(trouble.is_some())
            .el(
                |app: &mut App| match dialog::within::<Self>(&mut app.over.dialog) {
                    Some(it) => &mut it.name,
                    None => &mut app.input.nowhere,
                },
                |_: &mut App, _: &mut Tx| {},
                |app: &mut App, _: &mut Tx| done(app, false),
            );
        let message = matches!(self.what, Named::Tag(_)).then(|| {
            TextField::new(look, "naming/message", &self.message, "Message")
                .hint("Message, if it needs one")
                .el(
                    |app: &mut App| match dialog::within::<Self>(&mut app.over.dialog) {
                        Some(it) => &mut it.message,
                        None => &mut app.input.nowhere,
                    },
                    |_: &mut App, _: &mut Tx| {},
                    |app: &mut App, _: &mut Tx| done(app, false),
                )
        });
        let off = self.op(false).is_none();
        let and_switch = matches!(self.what, Named::BranchAt(_)).then(|| {
            Button::new(look, "naming/switch", "Create and Switch")
                .kind(Kind::Quiet)
                .help(
                    "Create it and switch to it",
                    vec!["Ctrl".into(), "Enter".into()],
                )
                .off(off)
                .on_press(|app: &mut App, _: &mut Tx| done(app, true))
                .el()
        });
        let foot = std::iter::once(
            Button::new(look, "naming/no", "Cancel")
                .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                .el(),
        );
        let yes = Button::new(look, "naming/yes", label)
            .kind(Kind::Main)
            .off(off)
            .on_press(|app: &mut App, _: &mut Tx| done(app, false));
        Sheet::new(look, "naming", title)
            .icon(icon)
            .about(about)
            .width(440.0)
            .body(
                std::iter::once(field)
                    .chain(message)
                    .chain(trouble.map(|why| words(why, style::META, c.danger))),
            )
            .foot(foot.chain(and_switch).chain([yes.el()]))
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, _: &mut Tx) -> News {
        if event.key == Key::Enter
            && event.mods.cmd
            && let Some((op, title)) = self.op(true)
        {
            let repository = self.repository.clone();
            app.change_repository(&repository, op, title);
            return News::Close;
        }
        News::None
    }
}

impl App {
    /// Asks for a name for `what` in `repository`.
    pub(super) fn ask_name(&mut self, repository: &Repository, what: Named, tx: &mut Tx) {
        self.show_naming(repository, what);
        tx.focus_when_shown(NAME, false);
    }

    /// The same without the keyboard in the field.
    pub(super) fn show_naming(&mut self, repository: &Repository, what: Named) {
        let mut name = TextEdit::new(match &what {
            Named::Branch(name) => name,
            _ => "",
        });
        name.anchor = 0;
        name.focus = name.text.len();
        self.show(Naming {
            repository: repository.clone(),
            what,
            name,
            message: TextEdit::default(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_git_does_not_take_are_known_before_it_is_asked() {
        for name in [
            "a b", "a~1", "-x", "/x", "x/", ".x", "x.", "a..b", "a//b", "x.lock", "a@{1}",
        ] {
            assert!(wrong(name).is_some(), "{name}");
        }
        for name in ["", "main", "feature/one", "v1.2.3", "é"] {
            assert_eq!(wrong(name), None, "{name}");
        }
    }
}
