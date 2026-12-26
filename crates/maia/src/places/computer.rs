//! The page of the drives: an ordinary list, whose items are not read from a folder.

use std::path::Path;

use maia_base::work::lock;
use maia_fs::facts::Room;
use maia_fs::listing::{About, Batch, Builder};
use maia_fs::look::Column;
use maia_ui::{Look, drive_sign, icons, line, meter, spinner, style};
use rune::{Color, El};

use super::volumes::{Fill, Volume};
use crate::app::App;
use crate::panel::Panel;
use crate::place;
use crate::tab::Tab;

/// The colour of the meter of a drive that is this full, on `fine` ground.
pub fn meter_color(look: &Look, fill: Fill, fine: Color) -> Color {
    let c = &look.colors;
    match fill {
        Fill::Fine => fine,
        Fill::Nearly => c.warn,
        Fill::Full => c.danger,
    }
}

impl App {
    /// Gives the drives to the tabs that show them. True when one did not have them.
    pub fn put_drives(&mut self) -> bool {
        if !self.sidebar.is_known() {
            return false;
        }
        let waits = |panel: &Panel| panel.tabs().iter().any(Tab::wants_drives);
        if !self.panels.iter().any(waits) {
            return false;
        }
        let rooms = self.sidebar.volumes.iter().map(|volume| {
            let [total, free] = volume.room.unwrap_or_default();
            let room = Room {
                total,
                free,
                system: volume.system.clone(),
                mounted: volume.is_mounted(),
            };
            (volume.path.clone(), room)
        });
        *lock(&self.engines.knowledge.rooms) = rooms.collect();
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            if tab.wants_drives() {
                tab.put(listed(&self.sidebar.volumes));
            }
        }
        true
    }

    /// Drives have come, gone or filled up: the tabs that show them get them anew.
    pub fn drives_changed(&mut self) {
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            if place::is_computer(&tab.path) {
                tab.read_again(&self.rules, &self.engines.shop);
            }
        }
    }

    /// The drive at `path`, or the one that `path` stands for.
    pub fn volume_at(&self, path: &Path) -> Option<&Volume> {
        self.sidebar
            .volumes
            .iter()
            .find(|volume| volume.path == path)
    }

    /// The drive that is the item `id` of `tab`.
    fn volume_of(&self, tab: &Tab, id: u32) -> Option<&Volume> {
        if !place::is_computer(&tab.path) {
            return None;
        }
        self.volume_at(&tab.path_of(id)?)
    }

    /// The sign of the item `id` when that is a drive, `size` points high.
    pub fn sign_of_drive(&self, tab: &Tab, id: u32, size: f32) -> Option<El> {
        let volume = self.volume_of(tab, id)?;
        let look = &self.look;
        let is_busy = volume
            .drive
            .as_ref()
            .is_some_and(|drive| self.is_drive_busy(drive));
        if is_busy {
            let ring = spinner(look, (size * 0.8).min(28.0), look.colors.quiet);
            return Some(rune::row().size(size, size).center().child(ring));
        }
        Some(drive_sign(look, size, volume.icon()))
    }

    /// What `column` says of the item `id` when that is a drive.
    pub fn say_of_drive(&self, tab: &Tab, id: u32, column: Column) -> Option<String> {
        if !place::is_computer(&tab.path) {
            return None;
        }
        let volume = self.volume_of(tab, id);
        Some(match (column, volume) {
            (Column::Type, Some(volume)) => volume.system.clone(),
            (Column::Size, Some(volume)) => volume.size(),
            _ => String::new(),
        })
    }

    /// How full the item `id` is when that is a drive, and what is left on it.
    pub fn room_of_drive(&self, tab: &Tab, id: u32, ink: Color) -> Option<El> {
        let look = &self.look;
        let volume = self.volume_of(tab, id)?;
        let color = meter_color(look, volume.fill(), look.colors.accent);
        let bar = volume.used().map(|used| {
            let bar = meter(look, used, color);
            rune::row().w(72.0).shrink().min_w(24.0).child(bar)
        });
        let words = match volume.room {
            Some(_) => volume.about(),
            None if volume.is_mounted() => String::new(),
            None if volume.icon().name == icons::LOCK.name => "Locked".into(),
            None => "Not mounted".into(),
        };
        Some(
            rune::row()
                .w_full()
                .gap(10.0)
                .items_center()
                .children(bar)
                .child(line(words, style::META, ink).truncate()),
        )
    }

    /// How full the item `id` is when that is a drive, for a line under its name.
    pub fn meter_of_drive(&self, tab: &Tab, id: u32) -> Option<El> {
        let volume = self.volume_of(tab, id)?;
        let look = &self.look;
        let color = meter_color(look, volume.fill(), look.colors.accent);
        let bar = volume.used().map(|used| meter(look, used, color));
        let row = rune::row().w_full().h(16.0).px(14.0).items_center();
        Some(row.children(bar))
    }

    /// Whether the item `id` is a drive that is not mounted.
    pub fn is_away(&self, tab: &Tab, id: u32) -> bool {
        self.volume_of(tab, id)
            .is_some_and(|volume| !volume.is_mounted())
    }
}

fn listed(volumes: &[Volume]) -> Batch {
    let mut builder = Builder::top();
    for volume in volumes {
        let used = volume
            .room
            .map_or(0, |[total, free]| total.saturating_sub(free));
        builder.placed(
            &volume.name,
            volume.path.clone(),
            &About::made_up(true, used, None),
        );
    }
    builder.finish()
}
