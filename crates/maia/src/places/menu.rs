//! What a drive, a phone or a server offers in menus and beside its name.

use maia_desktop::drives::{Act, Drive, Encryption};
use maia_ui::{Item, icons};

use super::volumes::Volume;
use crate::app::App;
use crate::popup::Lines;

/// What a press on the button beside a drive does: what one does before pulling it out, or else
/// what undoes that it is there.
pub fn way_out(drive: &Drive) -> Option<(Act, &'static str)> {
    if drive.removable && drive.is_mounted() {
        Some((Act::Eject, "Eject"))
    } else if drive.can_unmount() {
        Some((Act::Unmount, "Unmount"))
    } else {
        None
    }
}

impl App {
    /// Adds what can be done with `volume` to `lines`.
    pub fn drive_deeds(&self, volume: &Volume, lines: &mut Lines) {
        let Some(drive) = &volume.drive else { return };
        let busy = self.is_drive_busy(drive);
        let mut act = |label: &str, icon, act: Act| {
            let device = drive.device.clone();
            let item = Item::act(label).signed(Some(icon)).off_when(busy);
            lines.line(item, move |app, _| {
                app.drive_act(&device, &act, None);
            });
        };
        if drive.encryption == Encryption::Locked {
            act("Unlock…", &icons::LOCK_OPEN, Act::Mount);
        } else if !drive.is_mounted() {
            act("Mount", &icons::HARD_DRIVE, Act::Mount);
        }
        if drive.can_unmount() {
            act("Unmount", &icons::UNPLUG, Act::Unmount);
        }
        if drive.can_lock() {
            act("Lock", &icons::LOCK, Act::Lock);
        }
        if drive.removable {
            act("Eject", &icons::EJECT, Act::Eject);
        }
        if drive.can_format() {
            let device = drive.device.clone();
            let format = Item::act("Format…")
                .signed(Some(&icons::ERASER))
                .off_when(busy)
                .dangerous();
            lines
                .rule()
                .line(format, move |app, _| app.ask_format(&device));
        }
    }

    /// The same for the drive that the keyboard is at on the page of drives.
    pub fn deeds_of_chosen(&self, lines: &mut Lines) {
        let path = self.tab().cursor_path();
        if let Some(volume) = path.and_then(|path| self.volume_at(&path)) {
            self.drive_deeds(volume, lines);
        }
    }
}
