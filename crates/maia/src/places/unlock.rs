//! Asks for the passphrase of an encrypted drive.

use maia_base::say;
use maia_desktop::drives::{Act, Drive};
use maia_desktop::secret::Secret;
use maia_ui::{Button, Dialog as Sheet, Kind, icons, line, secret_field, style};
use rune::{Cx, El, SecretInput, Tx};

use super::drives::{AsksFirst, Landing};
use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::files::secret_in;

/// The question.
pub(super) struct Unlock {
    drive: Drive,
    to: Option<Landing>,
    typed: SecretInput,
    wrong: Option<String>,
    busy: bool,
    /// Whether the field had the keyboard once.
    begun: bool,
}

impl Unlock {
    pub(super) const FIELD: &str = "unlock/passphrase";

    pub(super) fn new(drive: Drive, to: Option<Landing>) -> Self {
        Self {
            drive,
            to,
            typed: SecretInput::empty().single_line(),
            wrong: None,
            busy: false,
            begun: false,
        }
    }

    /// It did not open, and why. The passphrase is asked for again.
    pub(super) fn refused(&mut self, why: String) {
        self.busy = false;
        self.wrong = Some(why);
        self.typed = SecretInput::empty().single_line();
    }

    fn go(app: &mut App) {
        let Some(it) = app.dialog_as::<Self>() else {
            return;
        };
        if it.busy || it.typed.is_empty() {
            return;
        }
        it.busy = true;
        it.wrong = None;
        let typed = it.typed.expose_secret(|text| Secret::new(text.to_owned()));
        let (drive, to) = (it.drive.clone(), it.to.clone());
        app.drive_begins(&drive, &Act::Unlock(typed), to);
    }
}

impl AsksFirst for Unlock {
    fn asked_for(&self, act: &Act, device: &str) -> bool {
        matches!(act, Act::Unlock(_)) && self.drive.device == device
    }
}

impl Dialog for Unlock {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let about = format!(
            "{} on {}, {}",
            say::size(self.drive.size),
            super::format::disk_name(&self.drive),
            self.drive.device
        );
        let field = secret_field(
            look,
            Self::FIELD,
            &self.typed,
            ["Passphrase"; 2],
            self.wrong.is_some(),
            |app: &mut App| secret_in(app, |it: &mut Self| &mut it.typed),
            |app: &mut App, _: &mut Tx| Self::go(app),
        );
        let wrong = self
            .wrong
            .as_ref()
            .map(|why| line(why.clone(), style::META, c.danger).role("alert"));
        Sheet::new(look, "unlock", format!("Unlock “{}”", self.drive.title()))
            .icon(&icons::LOCK)
            .about(about)
            .width(400.0)
            .body(std::iter::once(field).chain(wrong))
            .foot([
                Button::new(look, "unlock/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "unlock/yes", "Unlock")
                    .kind(Kind::Main)
                    .busy(self.busy)
                    .off(self.typed.is_empty())
                    .on_press(|app: &mut App, _: &mut Tx| Self::go(app))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if !std::mem::replace(&mut self.begun, true) {
            tx.focus_when_shown(Self::FIELD, false);
        }
        News::None
    }
}
