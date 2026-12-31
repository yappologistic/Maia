//! The password of an archive: asked for when something was refused for want of it, which is then
//! done again.

#[cfg(test)]
mod tests;

use std::any::Any;
use std::path::PathBuf;

use maia_ops::Task;
use maia_ops::archive::{Lock, Secret};
use maia_ui::{Button, Dialog as Sheet, Kind, icons, secret_field, style, words};
use rune::{Cx, El, SecretInput, Tx};

use super::common::name;
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::jobs::Running;
use crate::tab::Trouble;

const FIELD: &str = "password/field";

/// What is done once the password is given.
pub enum After {
    /// A job is started again.
    Job {
        /// It.
        task: Box<Task>,
        /// What is said once it went well.
        done: Option<String>,
    },
    /// A tab is read again.
    Look(u64),
    /// A file in the archive is opened.
    Open(PathBuf),
}

impl After {
    /// Starting `job` again.
    pub fn job(job: &Running) -> Self {
        Self::Job {
            task: Box::new(Task::clone(&job.job.task)),
            done: job.done.clone(),
        }
    }

    /// What it is for, under the question.
    fn told(&self) -> &'static str {
        match self {
            Self::Job { task, .. } => match task.as_ref() {
                Task::ChangeArchive { .. } => "The password is needed to change what is in it.",
                _ => "The password is needed to take things out of it.",
            },
            Self::Look(_) => "The password is needed to see what is in it.",
            Self::Open(_) => "The password is needed to open the file.",
        }
    }
}

/// The secret that `pick` finds in the dialog that is open. What is typed after it has gone goes
/// nowhere.
pub fn secret_in<T: Dialog>(
    app: &mut App,
    pick: impl FnOnce(&mut T) -> &mut SecretInput,
) -> &mut SecretInput {
    let dialog = app.over.dialog.as_deref_mut();
    let dialog = dialog.and_then(|dialog| (dialog as &mut dyn Any).downcast_mut());
    match dialog {
        Some(dialog) => pick(dialog),
        None => &mut app.files.nowhere,
    }
}

struct Password {
    archive: PathBuf,
    /// The last one was not right, and nothing was typed since.
    is_wrong: bool,
    typed: SecretInput,
    after: Option<After>,
    /// It has yet to be given the keyboard.
    is_new: bool,
}

impl Dialog for Password {
    fn holds_a_job(&self) -> bool {
        matches!(self.after, Some(After::Job { .. }))
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if std::mem::take(&mut self.is_new) {
            tx.focus_when_shown(FIELD, false);
        }
        News::None
    }

    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let is_wrong = self.is_wrong && self.typed.is_empty();
        let field = secret_field(
            look,
            FIELD,
            &self.typed,
            ["Password"; 2],
            is_wrong,
            |app: &mut App| secret_in(app, |it: &mut Self| &mut it.typed),
            |app: &mut App, tx: &mut Tx| app.unlock(tx),
        );
        let wrong = is_wrong.then(|| {
            words(
                "That was not the password. Try again.",
                style::TEXT,
                look.colors.danger,
            )
        });
        Sheet::new(
            look,
            "password",
            format!("“{}” is locked", name(&self.archive)),
        )
        .icon(&icons::LOCK)
        .about(self.after.as_ref().map_or("", After::told))
        .width(400.0)
        .body(std::iter::once(field).chain(wrong))
        .foot([
            Button::new(look, "password/no", "Cancel")
                .on_press(App::give_up_dialog)
                .el(),
            Button::new(look, "password/yes", "Unlock")
                .kind(Kind::Main)
                .off(self.typed.is_empty())
                .on_press(|app: &mut App, tx: &mut Tx| app.unlock(tx))
                .el(),
        ])
        .el(App::give_up_dialog)
    }
}

impl App {
    /// Asks for the password of `archive`, after what is asked already. `after` is done with it.
    pub fn ask_password(&mut self, archive: PathBuf, is_wrong: bool, after: After) {
        self.show_next(Password {
            archive,
            is_wrong,
            typed: SecretInput::empty(),
            after: Some(after),
            is_new: true,
        });
    }

    fn unlock(&mut self, tx: &mut Tx) {
        let Some(open) = self.dialog_as::<Password>() else {
            return;
        };
        let Some(secret) = open.typed.expose_secret(Secret::new) else {
            return;
        };
        let (archive, after) = (open.archive.clone(), open.after.take());
        self.close_dialog();
        self.engines.archives.set_password(&archive, secret);
        match after {
            Some(After::Job { task, done }) => self.start(*task, done),
            Some(After::Look(tab)) => {
                self.files.asked = None;
                let (rules, shop) = (&self.rules, &self.engines.shop);
                let mut tabs = self
                    .panels
                    .iter_mut()
                    .flat_map(crate::panel::Panel::tabs_mut);
                if let Some(tab) = tabs.find(|it| it.id == tab) {
                    tab.read(rules, shop);
                }
            }
            Some(After::Open(path)) => self.open_packed(path, tx),
            None => {}
        }
    }

    /// Asks for the password of the archive in the tab in front when that is all that keeps it
    /// from being seen. Once for each: closed, it stays closed until the button in the tab.
    pub fn poll_locked(&mut self) -> bool {
        let tab = self.tab();
        let Some(Trouble::Locked(archive, lock)) = &tab.trouble else {
            if !tab.is_busy() {
                self.files.asked = None;
            }
            return false;
        };
        let now = Some((tab.id, archive.clone()));
        if self.over.dialog.is_some() || self.over.popup.is_some() || self.files.asked == now {
            return false;
        }
        let (archive, lock, after) = (archive.clone(), *lock, After::Look(tab.id));
        self.files.asked = now;
        self.ask_password(archive, lock == Lock::WrongPassword, after);
        true
    }

    /// Asks for it again, from the button in the tab.
    pub fn unlock_tab(&mut self) {
        let tab = self.tab();
        if let Some(Trouble::Locked(archive, lock)) = &tab.trouble {
            let (archive, wrong) = (archive.clone(), *lock == Lock::WrongPassword);
            let after = After::Look(tab.id);
            self.ask_password(archive, wrong, after);
        }
    }
}
