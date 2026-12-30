//! The page of the drives: an ordinary list, whose items are not read from a folder.

use std::path::Path;

use maia_base::say;
use maia_base::work::lock;
use maia_config::saved::SavedView;
use maia_fs::facts::Room;
use maia_fs::listing::{About, Batch, Builder};
use maia_fs::look::{Column, SaveScope, ViewSettings};
use maia_ui::{Look, drive_sign, line, meter, spinner, style};
use rune::{Color, El};

use super::volumes::Volume;
use crate::app::App;
use crate::list::STOPS;
use crate::panel::Panel;
use crate::place;
use crate::tab::Tab;

/// From these shares on a drive is nearly full, and full.
const NEARLY: f32 = 0.8;
const FULL: f32 = 0.95;
/// The share from which Windows shows one as full. It has no step before that.
const RED: f32 = 0.9;

/// The size of the cards that drives are shown as.
const CARDS: f32 = STOPS[3];

/// How full a drive of `total` bytes is with `free` of them left: in `fine` as long as there is
/// room, and then in the colours of what to mind. None for one that says nothing.
pub fn room_meter(look: &Look, [total, free]: [u64; 2], fine: Color) -> Option<El> {
    if total == 0 {
        return None;
    }
    let used = (total.saturating_sub(free) as f64 / total as f64) as f32;
    Some(meter(look, used, ink(look, used, fine)))
}

/// The colour of the bar of a drive of which the share `used` is taken.
fn ink(look: &Look, used: f32, fine: Color) -> Color {
    let c = &look.colors;
    match used {
        RED.. if look.is_windows() => c.danger,
        _ if look.is_windows() => fine,
        FULL.. => c.danger,
        NEARLY.. => c.warn,
        _ => fine,
    }
}

/// The view `now` with drives as cards.
pub fn as_cards(now: &ViewSettings) -> ViewSettings {
    ViewSettings {
        zoom: CARDS,
        ..now.clone()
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
                tab.read(&self.rules, &self.engines.shop);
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
        if !tab.shows_drives() {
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
        let own = volume.system_icon();
        let own = own.and_then(|drive| self.system_drive(drive, size));
        Some(own.unwrap_or_else(|| drive_sign(look, size, volume.icon())))
    }

    /// What `column` says of the item `id` when that is a drive.
    pub fn say_of_drive(&self, tab: &Tab, id: u32, column: Column) -> Option<String> {
        if !tab.shows_drives() {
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
        let bar = volume.room;
        let bar = bar.and_then(|room| room_meter(look, room, look.colors.accent));
        let bar = bar.map(|bar| rune::row().w(72.0).shrink().min_w(24.0).child(bar));
        let words = match volume.room {
            Some(_) => volume.about(),
            None if volume.is_mounted() => String::new(),
            None if volume.is_locked() => "Locked".into(),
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
        let room = self.volume_of(tab, id)?.room;
        let look = &self.look;
        let bar = room.and_then(|room| room_meter(look, room, look.colors.accent));
        let row = rune::row().w_full().h(16.0).px(14.0).items_center();
        Some(row.children(bar))
    }

    /// How full the item `id` is when that is a drive, as a bar and in words, for its card.
    pub fn fullness_of_drive(&self, tab: &Tab, id: u32) -> (Option<El>, String) {
        let Some(volume) = self.volume_of(tab, id) else {
            return (None, String::new());
        };
        let look = &self.look;
        let Some(room) = volume.room else {
            return (None, volume.about());
        };
        let [total, free] = room.map(say::size);
        let bar = room_meter(look, room, look.colors.accent);
        (bar, format!("{free} free of {total}"))
    }

    /// The view of the page of the drives where none is kept for it: cards, in the manner of
    /// Windows. `now` is the view of the tab.
    pub fn view_of_drives(&self, path: &Path, now: &ViewSettings) -> Option<ViewSettings> {
        let are_cards = self.look.is_windows() && place::is_computer(path);
        are_cards.then(|| as_cards(now))
    }

    /// Remembers how somebody wants to see the page of the drives, in the manner of Windows: it
    /// begins as [`view_of_drives`](Self::view_of_drives) says, and is not to do so again once it
    /// was changed by hand. Asked with every frame.
    ///
    /// Only a change in a tab here is kept. What another window or panel kept is seen where the
    /// page is opened anew: a tab that took it, or wrote its own because the two differ, would
    /// never come to rest with one that does the same.
    pub fn poll_view_of_drives(&mut self) {
        let is_windows = self.look.is_windows();
        let mut kept = None;
        for tab in self.panels.iter_mut().map(Panel::tab_mut) {
            if !place::is_computer(&tab.path) || !tab.view_was_changed() || !is_windows {
                continue;
            }
            let is_for_here = match tab.scope {
                None => tab.lent().is_some(),
                Some(scope) => scope == SaveScope::ThisFolder,
            };
            if is_for_here {
                let scope = SaveScope::ThisFolder;
                tab.view_is_kept(Some(scope));
                let view = tab.settings.clone();
                kept = Some((tab.path.clone(), SavedView { scope, view }));
            }
        }
        if let Some((path, view)) = kept {
            self.saved.views.insert(path, view);
            self.keep_saved();
        }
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

#[cfg(test)]
mod tests {
    use maia_ui::Style;

    use super::*;

    #[test]
    fn in_the_manner_of_windows_only_a_full_drive_has_another_colour() {
        let mut look = Look::new(maia_theme::by_id("Day").colors());
        let c = look.colors;
        let inks = |look: &Look| [0.5, 0.85, 0.92, 0.99].map(|used| ink(look, used, c.accent));
        assert_eq!(inks(&look), [c.accent, c.warn, c.warn, c.danger]);
        look.style = Style::Windows;
        assert_eq!(inks(&look), [c.accent, c.accent, c.danger, c.danger]);
    }
}
