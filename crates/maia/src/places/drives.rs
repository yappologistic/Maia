//! What is done with a drive: it is mounted, ejected, locked or unlocked, and formatted.

use std::path::{Path, PathBuf};

use maia_desktop::drives::{Act, Drive, Encryption, IN_USE, WRONG_PASSPHRASE};
use rune::Tx;

use super::computer::as_cards;
use super::format::Format;
use super::in_use::InUse;
use super::unlock::Unlock;
use crate::app::App;
use crate::panel::Panel;
use crate::panels::{Edge, Id};
use crate::place;
use crate::tab::Moment;

/// Where a drive is shown once it is mounted, or a share once it is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// In the tab that asked for it.
    Here,
    /// In a tab of its own, in front or not.
    Tab(bool),
    /// In a panel of its own.
    Split(Edge),
}

/// A place in the window that waits for a drive or a share.
#[derive(Clone, Debug, PartialEq)]
pub struct Landing {
    panel: Id,
    way: Way,
    /// The tab that was in front, and what it showed. Who has gone elsewhere meanwhile stays
    /// there.
    from: (u64, PathBuf),
}

/// Something that was done with a drive, or was not.
pub struct Done {
    drive: Drive,
    act: Act,
    to: Option<Landing>,
    result: Result<Option<PathBuf>, String>,
}

/// What is said when `act` worked on `drive`.
fn worked(act: &Act, drive: &Drive) -> String {
    let name = drive.title();
    match act {
        Act::Mount => format!("Mounted {name}"),
        Act::Unlock(_) => format!("Unlocked {name}"),
        Act::Unmount if matches!(drive.encryption, Encryption::Inside(_)) => {
            format!("Unmounted and locked {name}")
        }
        Act::Unmount => format!("Unmounted {name}"),
        Act::Lock => format!("Locked {name}"),
        Act::Eject => format!("{name} can be safely removed"),
        Act::Format(filesystem, label) if label.is_empty() => {
            format!("Formatted {name} as {}", filesystem.name())
        }
        Act::Format(filesystem, label) => {
            format!("Formatted {name} as {} “{label}”", filesystem.name())
        }
    }
}

impl App {
    /// The drive `device` as it is now.
    pub fn drive(&self, device: &str) -> Option<Drive> {
        let now = self.engines.devices.now();
        now.drives
            .iter()
            .find(|drive| drive.device == device)
            .cloned()
    }

    /// Every drive on the disk that `drive` is on, itself too.
    pub(super) fn on_the_disk(&self, drive: &Drive) -> Vec<Drive> {
        let now = self.engines.devices.now();
        let same = |other: &&Drive| other.disk.device == drive.disk.device;
        now.drives.iter().filter(same).cloned().collect()
    }

    /// Whether `path` is no folder that a tab can go to as it is: it stands for a drive that is not
    /// mounted, or for the trash where only the system shows it.
    pub fn is_no_folder_yet(&self, path: &Path) -> bool {
        place::unmounted(path).is_some() || self.is_shown_by_system(path)
    }

    /// Opens what [`is_no_folder_yet`](Self::is_no_folder_yet) for the panel `id`, and says whether
    /// `path` was that.
    pub fn opens_otherwise(&mut self, path: &Path, id: Id, way: Way) -> bool {
        if let Some(device) = place::unmounted(path) {
            self.open_drive(device, id, way);
        } else if self.is_shown_by_system(path) {
            self.launch(vec![path.to_path_buf()]);
        } else {
            return false;
        }
        true
    }

    /// Mounts the drive `device` and shows it in the panel `id`.
    fn open_drive(&mut self, device: &str, id: Id, way: Way) {
        let to = self.landing(id, way);
        self.drive_act(device, &Act::Mount, Some(to));
    }

    /// The panel `id` as it is now, for what opens in it later.
    pub(super) fn landing(&self, id: Id, way: Way) -> Landing {
        let tab = self.tab_of(id);
        Landing {
            panel: id,
            way,
            from: tab
                .map(|tab| (tab.id, tab.path.clone()))
                .unwrap_or_default(),
        }
    }

    /// Does `act` with the drive `device`, and shows what it holds at `to` when it is there.
    pub fn drive_act(&mut self, device: &str, act: &Act, to: Option<Landing>) {
        let Some(drive) = self.drive(device) else {
            self.notices.complain("That drive is no longer connected");
            self.engines.devices.look_again();
            return;
        };
        if matches!(act, Act::Mount) {
            if drive.encryption == Encryption::Locked {
                self.show(Unlock::new(drive, to));
                return;
            }
            if let (Some(folder), Some(to)) = (drive.mounts.first(), &to) {
                self.land_at(to, folder.clone());
                return;
            }
        }
        self.drive_begins(&drive, act, to);
    }

    /// The same with a drive as it was shown. The engine looks again whether it still is that
    /// one before anything is written.
    pub(super) fn drive_begins(&mut self, drive: &Drive, act: &Act, to: Option<Landing>) {
        self.leave(&self.folders_taken(drive, act));
        let (tell, wake) = (self.places.tell.clone(), self.engines.bell.wake());
        let (shown, what) = (drive.clone(), act.clone());
        let over = move |result| {
            let done = Done {
                drive: shown,
                act: what,
                to,
                result,
            };
            if tell.send(done).is_ok() {
                wake.wake();
            }
        };
        let begun = self.engines.disks.begin(drive, act.clone(), over.clone());
        if let Err(why) = begun {
            over(Err(why));
        }
    }

    /// The folders that are gone once `act` is done with `drive`.
    fn folders_taken(&self, drive: &Drive, act: &Act) -> Vec<PathBuf> {
        match act {
            Act::Mount | Act::Unlock(_) => Vec::new(),
            Act::Unmount | Act::Lock => drive.mounts.clone(),
            Act::Eject | Act::Format(..) => {
                let on_it = self.on_the_disk(drive).into_iter();
                on_it.flat_map(|it| it.mounts).collect()
            }
        }
    }

    /// Whether something is done with `drive` now.
    pub fn is_drive_busy(&self, drive: &Drive) -> bool {
        self.engines.disks.is_busy(drive)
    }

    /// Tabs in `folders` show the drives instead: what a tab shows is in use.
    pub(super) fn leave(&mut self, folders: &[PathBuf]) {
        if folders.is_empty() {
            return;
        }
        // Folders on it may be being added up.
        self.engines.totals.stop();
        let computer = Path::new(place::COMPUTER);
        let view = self.saved.saved_view_for(computer);
        let are_cards = self.look.is_windows();
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            if folders.iter().any(|folder| tab.path.starts_with(folder)) {
                let to = Moment::new(computer.into());
                let cards = || are_cards.then(|| (as_cards(tab.view_elsewhere()), None));
                let view = view.clone().or_else(cards);
                tab.go(to, view, &self.rules, &self.engines.shop);
            }
        }
        self.rewatch();
    }

    pub(super) fn drive_done(&mut self, done: Done, tx: &mut Tx) {
        self.engines.devices.look_again();
        self.sidebar.look(&self.engines);
        let Done {
            drive,
            act,
            to,
            result,
        } = done;
        match result {
            Ok(folder) => {
                self.stop_asking(&drive, &act);
                match folder.zip(to) {
                    Some((folder, to)) if self.waits(&to) => self.land_at(&to, folder),
                    _ => self.notices.done(worked(&act, &drive)),
                }
            }
            Err(why) => {
                if let Some(unlock) = self.dialog_for::<Unlock>(&drive, &act) {
                    unlock.refused(why);
                    tx.focus_when_shown(Unlock::FIELD, false);
                } else if why == IN_USE {
                    self.stop_asking(&drive, &act);
                    self.drive_failed(&drive, &act, &why);
                } else if let Some(format) = self.dialog_for::<Format>(&drive, &act) {
                    format.refused(why);
                    tx.focus_when_shown(Format::NAME, false);
                } else if matches!(act, Act::Unlock(_)) && why == WRONG_PASSPHRASE {
                    // The question was closed before the answer came.
                    self.notices
                        .complain(format!("Wrong passphrase for {}", drive.title()));
                } else {
                    self.drive_failed(&drive, &act, &why);
                }
            }
        }
    }

    /// Says why `act` was not done. When programs keep the drive, it shows which.
    fn drive_failed(&mut self, drive: &Drive, act: &Act, why: &str) {
        if why == IN_USE && self.over.dialog.is_none() {
            let folders = self.folders_taken(drive, act);
            let wake = self.engines.bell.wake();
            self.show(InUse::new(drive.clone(), act.clone(), folders, wake));
            return;
        }
        let (verb, name) = (act.verb(), drive.title());
        self.notices
            .complain(format!("Couldn’t {verb} {name}: {why}"));
    }

    /// Whether the place `to` still is as it was when the drive was asked for.
    pub(super) fn waits(&self, to: &Landing) -> bool {
        let tab = self.tab_of(to.panel);
        to.way != Way::Here || tab.is_some_and(|tab| (tab.id, &tab.path) == (to.from.0, &to.from.1))
    }

    pub(super) fn land_at(&mut self, to: &Landing, folder: PathBuf) {
        let moment = Moment::new(folder);
        match to.way {
            Way::Here => self.go(to.panel, moment),
            Way::Tab(front) => self.new_tab(to.panel, moment, front),
            Way::Split(edge) => self.split(to.panel, moment, edge),
        }
    }
}

/// A dialog that asks before something is done with one drive.
pub(super) trait AsksFirst: crate::dialog::Dialog {
    /// Whether it asked for `act` with the drive `device`.
    fn asked_for(&self, act: &Act, device: &str) -> bool;
}

impl App {
    /// The dialog that is open, when it is the one that asked for `act` with `drive`.
    fn dialog_for<T: AsksFirst>(&mut self, drive: &Drive, act: &Act) -> Option<&mut T> {
        self.dialog_as::<T>()
            .filter(|dialog| dialog.asked_for(act, &drive.device))
    }

    /// Closes that dialog.
    fn stop_asking(&mut self, drive: &Drive, act: &Act) {
        if self.dialog_for::<Unlock>(drive, act).is_some()
            || self.dialog_for::<Format>(drive, act).is_some()
        {
            self.close_dialog();
        }
    }
}
