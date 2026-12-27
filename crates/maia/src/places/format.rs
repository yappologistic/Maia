//! Asks before a drive is erased: which one, as what, and once more by its name.

use std::sync::Arc;

use maia_base::say;
use maia_desktop::devices::Snapshot;
use maia_desktop::drives::{Act, Drive, Filesystem, is_confirmed, label_for, suggested_label};
use maia_ui::{
    Button, Dialog as Sheet, Kind, Look, Segments, TextField, icons, line, notice, style, words,
};
use rune::{Cx, El, TextEdit, Tx};

use super::drives::AsksFirst;
use crate::app::App;
use crate::dialog::{Dialog, News};

const LABEL: &str = "format/label";
/// How wide the words before the fields are.
const SIDE: f32 = 64.0;
/// Volumes that are named as lost; the others are counted.
const NAMED: usize = 4;

/// The question.
pub(super) struct Format {
    /// The drive it is about. Nothing begins unless this very one is still there.
    drive: Drive,
    /// All that is on its disk.
    lost: Vec<Drive>,
    seen: Arc<Snapshot>,
    filesystem: Filesystem,
    label: TextEdit,
    /// The name of the drive, typed to say that it is the one.
    typed: TextEdit,
    busy: bool,
    refused: Option<String>,
    begun: bool,
}

/// What the maker calls the disk that `drive` is on.
pub(super) fn disk_name(drive: &Drive) -> &str {
    let model = drive.disk.model.trim();
    if model.is_empty() {
        "a disk without a name"
    } else {
        model
    }
}

impl Format {
    /// The field for the name of the drive.
    pub(super) const NAME: &str = "format/name";

    pub(super) fn refused(&mut self, why: String) {
        self.busy = false;
        self.typed = TextEdit::default();
        self.refused = Some(why);
    }

    fn label(&self) -> Result<String, String> {
        label_for(self.filesystem, &self.label.text)
    }

    fn is_ready(&self) -> bool {
        !self.busy && self.label().is_ok() && is_confirmed(&self.drive, &self.typed.text)
    }

    /// Takes in how the disk is now. False when it is not there any more, or another one is.
    fn look(&mut self, app: &App) -> bool {
        let Some(now) = app.drive(&self.drive.device) else {
            return false;
        };
        if now.disk != self.drive.disk || !now.can_format() {
            return false;
        }
        if now.title() != self.drive.title() {
            self.typed = TextEdit::default();
        }
        self.lost = app.on_the_disk(&now);
        self.drive = now;
        true
    }

    /// Erases the drive, when all is as it was shown.
    fn go(app: &mut App) {
        let Some(it) = app.dialog_as::<Self>().filter(|it| it.is_ready()) else {
            return;
        };
        let (shown, Ok(label)) = (it.drive.clone(), it.label()) else {
            return;
        };
        let act = Act::Format(it.filesystem, label);
        // The disk that was shown, and no other one in the same port.
        let now = app.drive(&shown.device);
        if now.is_none_or(|now| now != shown) {
            app.close_dialog();
            app.notices.complain(format!(
                "{} has changed. Nothing was erased.",
                shown.title()
            ));
            return;
        }
        if let Some(it) = app.dialog_as::<Self>() {
            it.busy = true;
            it.refused = None;
        }
        app.drive_begins(&shown, &act, None);
    }

    fn loss(&self, look: &Look) -> El {
        let size = say::size(self.drive.disk.size.max(self.drive.size));
        // The disk itself is one of them when it has partitions, and holds nothing then.
        let parts = self
            .lost
            .iter()
            .filter(|drive| self.lost.len() == 1 || drive.device != drive.disk.device);
        let count = parts.clone().count();
        let mut names: Vec<String> = parts
            .take(NAMED)
            .map(|drive| format!("“{}”", drive.title()))
            .collect();
        if count > NAMED {
            names.push(format!("{} more", count - NAMED));
        }
        let names = match names.as_slice() {
            [] => String::new(),
            [one] => format!(" It holds {one}."),
            [first @ .., last] => format!(" It holds {} and {last}.", first.join(", ")),
        };
        let what = format!(
            "Everything on this {size} drive will be erased: every partition and every file.{names}"
        );
        notice(look, &icons::TRIANGLE_ALERT, look.colors.danger, what)
    }

    /// What the drive can be formatted as.
    fn kinds(&self, look: &Look) -> El {
        Segments::new(
            look,
            "format/as",
            "Format as",
            Filesystem::ALL.map(Filesystem::name),
            Filesystem::ALL
                .iter()
                .position(|known| *known == self.filesystem)
                .unwrap_or_default(),
        )
        .fills()
        .el(|app: &mut App, at, _: &mut Tx| {
            let chosen = Filesystem::ALL.get(at).copied();
            if let (Some(it), Some(kind)) = (app.dialog_as::<Self>(), chosen) {
                it.choose(kind);
            }
        })
    }

    fn choose(&mut self, kind: Filesystem) {
        if self.busy {
            return;
        }
        // A label that was not changed fits what is chosen now.
        if self.label.text == suggested_label(&self.drive, self.filesystem) {
            self.label = TextEdit::new(suggested_label(&self.drive, kind));
        }
        self.filesystem = kind;
    }

    /// The field in which one types what the drive is called before it is erased.
    fn sure(&self, look: &Look) -> El {
        let title = self.drive.title();
        let confirm = TextField::new(
            look,
            Self::NAME,
            &self.typed,
            format!("Type {title} to confirm"),
        )
        .hint("Name of the drive")
        .el(
            |app: &mut App| app.field_in(|it: &mut Self| &mut it.typed),
            |_: &mut App, _: &mut Tx| {},
            |app: &mut App, _: &mut Tx| Self::go(app),
        );
        rune::col()
            .w_full()
            .gap(6.0)
            .mt(4.0)
            .child(words(
                format!("Type “{title}” to confirm that this is the drive."),
                style::TEXT,
                look.colors.ink,
            ))
            .child(rune::row().w_full().child(confirm.grow(1.0)))
    }
}

/// A field with what it is before it.
fn labelled(look: &Look, label: &str, field: El) -> El {
    rune::row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(line(label, style::TEXT, look.colors.quiet).w(SIDE))
        .child(rune::row().grow(1.0).min_w(0.0).child(field.grow(1.0)))
}

/// Words under a field.
fn below(what: El) -> El {
    rune::row()
        .w_full()
        .pl(SIDE + 12.0)
        .mt(-6.0)
        .child(what.shrink().min_w(0.0))
}

impl AsksFirst for Format {
    fn asked_for(&self, act: &Act, device: &str) -> bool {
        matches!(act, Act::Format(..)) && self.drive.device == device
    }
}

impl Dialog for Format {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let title = self.drive.title();
        let size = say::size(self.drive.disk.size.max(self.drive.size));
        let about = format!(
            "{size}, {}, {}",
            disk_name(&self.drive),
            self.drive.disk.device
        );
        let label = self.label();
        let name = TextField::new(look, LABEL, &self.label, "Name")
            .hint("No name")
            .wrong(label.is_err())
            .el(
                |app: &mut App| app.field_in(|it: &mut Self| &mut it.label),
                |_: &mut App, _: &mut Tx| {},
                |_: &mut App, tx: &mut Tx| tx.focus(Self::NAME, true),
            );
        let wrong = label
            .err()
            .map(|why| below(line(why, style::META, c.danger).role("alert")));
        let refused = self
            .refused
            .as_ref()
            .map(|why| words(why.clone(), style::TEXT, c.danger).role("alert"));
        let about_kind = below(words(self.filesystem.about(), style::META, c.quiet));
        let body = [
            self.loss(look),
            labelled(look, "Format as", self.kinds(look)),
            about_kind,
            labelled(look, "Name", name),
        ];
        Sheet::new(look, "format", format!("Format “{title}”"))
            .icon(&icons::HARD_DRIVE)
            .about(about)
            .width(460.0)
            .alert()
            .body(
                body.into_iter()
                    .chain(wrong)
                    .chain([self.sure(look)])
                    .chain(refused),
            )
            .foot([
                Button::new(look, "format/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "format/yes", "Erase and Format")
                    .kind(Kind::Danger)
                    .busy(self.busy)
                    .off(!self.is_ready())
                    .on_press(|app: &mut App, _: &mut Tx| Self::go(app))
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        if !std::mem::replace(&mut self.begun, true) {
            tx.focus_when_shown(LABEL, false);
        }
        let now = app.engines.devices.now();
        // While it is being formatted, the disk is anything.
        if self.busy || Arc::ptr_eq(&now, &self.seen) {
            return News::None;
        }
        self.seen = now;
        if self.look(app) {
            return News::Some;
        }
        let title = self.drive.title();
        app.notices.complain(match &self.refused {
            // It may have been erased before it failed.
            Some(why) => format!("Couldn’t format {title}: {why}"),
            None => format!("{title} is no longer connected. Nothing was erased."),
        });
        News::Close
    }
}

impl App {
    /// Asks whether the drive `device` is to be erased, and as what it is made anew.
    pub fn ask_format(&mut self, device: &str) {
        let Some(drive) = self.drive(device) else {
            self.notices.complain("That drive is no longer connected");
            return;
        };
        if !drive.can_format() {
            self.notices
                .complain("Only a removable drive can be formatted here");
            return;
        }
        let lost = self.on_the_disk(&drive);
        let filesystem = Filesystem::Exfat;
        let label = TextEdit::new(suggested_label(&drive, filesystem));
        let seen = self.engines.devices.now();
        self.show(Format {
            drive,
            lost,
            seen,
            filesystem,
            label,
            typed: TextEdit::default(),
            busy: false,
            refused: None,
            begun: false,
        });
    }
}
