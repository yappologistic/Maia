//! Places that are more than a folder: the drives and phones of this computer, servers, and the
//! window that asks for a file on behalf of another program.

pub mod computer;
mod connect;
pub mod drives;
mod format;
mod in_use;
pub mod menu;
mod network;
pub mod picker;
mod unlock;
pub mod volumes;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use maia_base::words::BIN;
use maia_desktop::devices::Snapshot;
use maia_desktop::network::{Kind, Place};
use maia_ui::icons;
use rune::{Icon, Tx};

use crate::app::App;
use crate::place;
use crate::tab::{Moment, Tab};
pub use connect::ask as ask_server;
use drives::Done;

/// What is under way with drives and other places.
pub struct Places {
    /// The drives and places that are drawn now.
    seen: Arc<Snapshot>,
    /// Where threads say that a drive is mounted, ejected or formatted.
    tell: Sender<Done>,
    done: Receiver<Done>,
    /// Whether files are being copied or deleted, which fills drives or empties them.
    busy: bool,
    /// Whether something on screen has changed since the drives were asked how full they are,
    /// and when that was, on the window's clock.
    stirred: bool,
    looked: f64,
    /// Shares and devices that are being opened, and the addresses of those being closed.
    joining: Vec<network::Joining>,
    leaving: Vec<String>,
}

impl Default for Places {
    fn default() -> Self {
        let (tell, done) = channel();
        Self {
            seen: Arc::default(),
            tell,
            done,
            busy: false,
            stirred: false,
            looked: 0.0,
            joining: Vec::new(),
            leaving: Vec::new(),
        }
    }
}

impl Places {
    /// The phones and shares that are known.
    pub fn shares(&self) -> impl Iterator<Item = &Place> {
        self.seen.places.iter()
    }

    /// The one that `path` is in.
    fn share_around(&self, path: &Path) -> Option<&Place> {
        let mut all = self.shares();
        all.find(|it| it.folder.as_ref().is_some_and(|at| path.starts_with(at)))
    }
}

/// The sign of a share or a device.
pub fn share_sign(kind: Kind) -> &'static Icon {
    match kind {
        Kind::Share => &icons::GLOBE,
        Kind::Phone => &icons::SMARTPHONE,
        Kind::Camera => &icons::CAMERA,
    }
}

impl App {
    /// The trash, the share or the device that `path` is in, and what it is called. The folders
    /// it lies in mean nothing to a person, so a path begins with it.
    pub fn begins_at(&self, path: &Path) -> Option<(PathBuf, String)> {
        if let Some(bin) = self.engines.around.bin.around(path) {
            return Some((bin.to_owned(), BIN.into()));
        }
        let share = self.places.share_around(path)?;
        Some((share.folder.clone()?, share.name.clone()))
    }

    /// The room on the drive that `path` is on, and how much of it is free.
    pub fn room_at(&self, path: &Path) -> Option<[u64; 2]> {
        // A phone and most servers do not say, and the drive below their folders is another.
        if self.places.share_around(path).is_some() {
            return None;
        }
        let on = self
            .sidebar
            .volumes
            .iter()
            .filter(|drive| path.starts_with(&drive.path));
        on.max_by_key(|drive| drive.path.as_os_str().len())
            .and_then(|drive| drive.room)
    }

    /// The name of the disk of the system at the folder above all, as the style of macOS has it in
    /// place of "/".
    pub fn name_of_disk(&self, path: &Path) -> Option<String> {
        if !self.look.is_mac() || path.parent().is_some() {
            return None;
        }
        self.volume_at(path).map(|volume| volume.name.clone())
    }

    /// What a place is called: "Home", "Downloads", the name of its folder. The style of macOS has
    /// the folder's own name for the home folder and for those in it, as Finder does.
    pub fn name_of_path(&self, path: &Path) -> String {
        let around = &self.engines.around;
        if let Some(place) = self.sidebar.places.iter().find(|it| it.path == path) {
            let is_own = self.look.is_mac()
                && path.starts_with(&around.folders.home)
                && path != around.bin.front();
            return if is_own {
                let name = path.file_name();
                name.map_or_else(|| place.name.clone(), maia_base::names::shown)
            } else {
                place.name.clone()
            };
        }
        let mut beside = self.sidebar.beside.iter().filter(|_| self.look.is_mac());
        if let Some(place) = beside.find(|it| it.path == path) {
            return place.name.clone();
        }
        if let Some(name) = self.name_before(path).or_else(|| self.name_of_disk(path)) {
            return name;
        }
        let root = self.begins_at(path).filter(|(root, _)| root == path);
        root.map_or_else(|| place::name(path), |(_, name)| name)
    }

    /// What a step on the way back or forward is called.
    pub fn name_of(&self, step: &Moment) -> String {
        match &step.smart {
            Some(smart) => smart.name.clone(),
            None if step.flat => format!("{}, expanded", self.name_of_path(&step.path)),
            None => self.name_of_path(&step.path),
        }
    }

    /// What a tab is called.
    pub fn title_of(&self, tab: &Tab) -> String {
        if tab.hides_list() || tab.smart.is_some() {
            tab.title()
        } else {
            self.name_of_path(&tab.path)
        }
    }

    /// Takes in what came and went, and what is done with a drive. True when there is something
    /// new to see.
    pub fn poll_places(&mut self, tx: &mut Tx) -> bool {
        self.ask_rooms(tx.clock());
        let mut changed = self.see_devices();
        let (engines, saved) = (&self.engines, &self.saved);
        self.sidebar.check(engines, &saved.bookmarks, &saved.visits);
        while let Ok(done) = self.places.done.try_recv() {
            changed = true;
            self.drive_done(done, tx);
        }
        self.poll_joining(tx) || changed
    }

    /// Something in a folder on screen has changed: a drive may have less room now.
    pub fn stirred(&mut self) {
        self.places.stirred = true;
    }

    /// Asks how full the drives are when that may have changed.
    fn ask_rooms(&mut self, clock: f64) {
        /// Seconds between two questions while files keep changing.
        const PACE: f64 = 3.0;
        let busy = !self.jobs.running.is_empty();
        let over = std::mem::replace(&mut self.places.busy, busy) && !busy;
        let due = clock - self.places.looked > PACE;
        if over || (due && (busy || self.places.stirred)) {
            self.places.stirred = false;
            self.places.looked = clock;
            self.sidebar.recheck();
            self.sidebar.look(&self.engines);
        }
    }

    /// Looks at the drives anew when one came or went.
    pub fn see_devices(&mut self) -> bool {
        let now = self.engines.devices.now();
        let mut is_new = !Arc::ptr_eq(&now, &self.places.seen);
        if is_new {
            self.places.seen = now;
            self.engines.drives.look_again();
            self.look_for_lost();
            self.sidebar.look(&self.engines);
        }
        is_new |= self.sidebar.poll_marks();
        if self.sidebar.poll(&self.engines) {
            self.drives_changed();
            is_new = true;
        }
        // Before tabs are asked, so that a page of drives is never seen without them.
        self.put_drives() || is_new
    }
}
