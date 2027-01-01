//! Commands for how folders are shown: the view, the order, the groups, what is hidden.

use std::path::Path;

use maia_config::saved::SavedView;
use maia_config::{Command, Settings};
use maia_fs::look::{GroupBy, SaveScope, SortKey};
use maia_ui::Item;
use rune::Tx;

use crate::app::App;
use crate::chrome;
use crate::early::Early;
use crate::list::{MAC_USUAL, Mode, STOPS};
use crate::manner;
use crate::panels::Id;
use crate::popup::Lines;
use crate::size;
use crate::tab::Glance;

/// The size a command sets.
fn zoom_of(command: Command) -> Option<f32> {
    let at = match command {
        Command::ViewDetails => 0,
        Command::ViewTree => 1,
        Command::ViewList => 2,
        Command::ViewMedium => 3,
        Command::ViewLarge => 4,
        Command::ViewXL => 5,
        _ => return None,
    };
    STOPS.get(at).copied()
}

/// The group a command sets.
fn group_of(command: Command) -> Option<GroupBy> {
    Some(match command {
        Command::GroupNone => GroupBy::None,
        Command::GroupName => GroupBy::Name,
        Command::GroupType => GroupBy::Type,
        Command::GroupDate => GroupBy::Modified,
        Command::GroupCreated => GroupBy::Created,
        Command::GroupAccessed => GroupBy::Accessed,
        Command::GroupSize => GroupBy::Size,
        Command::GroupItems => GroupBy::TotalItems,
        Command::GroupUsage => GroupBy::Usage,
        Command::GroupDeleted => GroupBy::Deleted,
        Command::GroupOriginal => GroupBy::Original,
        Command::GroupFree => GroupBy::FreeSpace,
        Command::GroupFs => GroupBy::FileSystem,
        Command::GroupFull => GroupBy::PercentFull,
        Command::GroupTag => GroupBy::Tag,
        Command::GroupTaken => GroupBy::Taken,
        Command::GroupOrigin => GroupBy::Origin,
        _ => return None,
    })
}

/// The order a command sets, and which way round when it says so.
fn order_of(command: Command) -> Option<(SortKey, Option<bool>)> {
    Some(match command {
        Command::SortName => (SortKey::Name, None),
        Command::SortSize => (SortKey::Size, None),
        Command::SortModified => (SortKey::Modified, None),
        Command::SortType => (SortKey::Type, None),
        Command::SortCreated => (SortKey::Created, None),
        Command::SortTags => (SortKey::Tags, None),
        Command::SortTaken => (SortKey::Taken, None),
        Command::SortDimensions => (SortKey::Dimensions, None),
        Command::SortDuration => (SortKey::Duration, None),
        Command::SortColour => (SortKey::Colour, None),
        Command::SortNameAsc => (SortKey::Name, Some(false)),
        Command::SortNameDesc => (SortKey::Name, Some(true)),
        Command::SortSizeAsc => (SortKey::Size, Some(false)),
        Command::SortSizeDesc => (SortKey::Size, Some(true)),
        Command::SortFullAsc => (SortKey::Usage, Some(false)),
        Command::SortFullDesc => (SortKey::Usage, Some(true)),
        _ => return None,
    })
}

impl App {
    pub(super) fn run_look(&mut self, command: Command, tx: &mut Tx) -> bool {
        if let Some(zoom) = zoom_of(command) {
            let is_finder = self.look.is_mac() && command == Command::ViewMedium;
            self.set_zoom(if is_finder { MAC_USUAL } else { zoom });
            return true;
        }
        if let Some(group) = group_of(command) {
            self.group_by(group);
            return true;
        }
        if let Some((key, desc)) = order_of(command) {
            self.tab_mut().sort_by(key, desc);
            return true;
        }
        let id = self.panels.active();
        match command {
            // A second time goes back to the list. In Finder nothing happens then.
            Command::ViewColumns => {
                let stays = self.look.is_mac();
                let settings = &mut self.tab_mut().settings;
                settings.stack_view = false;
                settings.column_view = stays || !settings.column_view;
                self.tab_mut().refresh();
            }
            Command::ViewStack => {
                let stays = self.look.is_mac();
                let settings = &mut self.tab_mut().settings;
                settings.column_view = false;
                settings.stack_view = stays || !settings.stack_view;
                self.tab_mut().refresh();
            }
            Command::ZoomIn | Command::ZoomOut => {
                let tab = self.tab();
                // Columns and the stack have one size.
                if tab.mode().has_sizes() {
                    let larger = command == Command::ZoomIn;
                    self.set_zoom(Mode::zoom_step(tab.settings.zoom, larger));
                }
            }
            Command::ToggleFlatten => self.toggle_flat(id),
            Command::FocusFilter => self.go_to_filter(id, tx),
            Command::ToggleHidden => self.change(|settings| &mut settings.show_hidden),
            Command::ToggleSystem => self.change(|settings| &mut settings.show_system),
            Command::ToggleExtensions => self.change(|settings| &mut settings.show_ext),
            Command::ToggleFoldersFirst => {
                let on = !manner::has_folders_first(&self.settings);
                manner::set_folders_first(&mut self.settings, on);
                self.keep_settings();
            }
            Command::ToggleRecentsOnTop => self.change(|settings| &mut settings.recents_on_top),
            Command::ToggleReadme => self.toggle_readme(),
            Command::ToggleAnimations => self.change(|settings| &mut settings.animations),
            Command::ToggleSmooth => self.toggle_smooth(),
            Command::ToggleRecents => self.change(|settings| &mut settings.highlight_recents),
            Command::FontBigger => self.set_font(size::next(self.settings.font_size, true)),
            Command::FontSmaller => self.set_font(size::next(self.settings.font_size, false)),
            Command::GroupCollapseAll => self.fold_all(true),
            Command::GroupExpandAll => self.fold_all(false),
            Command::SavedView => self.ask_view(tx),
            _ => return false,
        }
        true
    }

    pub(super) fn on_look(&self, command: Command) -> Option<bool> {
        let (settings, tab) = (&self.settings, self.tab());
        if let Some(zoom) = zoom_of(command) {
            let own = !tab.settings.column_view && !tab.settings.stack_view;
            let nearest = STOPS.iter().min_by(|a, b| {
                (*a - tab.settings.zoom)
                    .abs()
                    .total_cmp(&(*b - tab.settings.zoom).abs())
            });
            return Some(own && nearest.is_some_and(|stop| (stop - zoom).abs() < 0.01));
        }
        if let Some(group) = group_of(command) {
            return Some(tab.settings.group == group);
        }
        if let Some((key, desc)) = order_of(command) {
            let same = tab.settings.sort == key;
            return Some(same && desc.is_none_or(|desc| tab.settings.desc == desc));
        }
        Some(match command {
            Command::ViewColumns => tab.settings.column_view,
            Command::ViewStack => tab.settings.stack_view,
            Command::ToggleFlatten => tab.flat || tab.is_unfolded(),
            Command::ToggleHidden => settings.show_hidden,
            Command::ToggleSystem => settings.show_system,
            Command::ToggleExtensions => settings.show_ext,
            Command::ToggleFoldersFirst => manner::has_folders_first(settings),
            Command::ToggleRecentsOnTop => settings.recents_on_top,
            Command::ToggleReadme => settings.show_readme,
            Command::ToggleAnimations => settings.animations,
            Command::ToggleSmooth => settings.animations && settings.smooth_animations,
            Command::ToggleRecents => settings.highlight_recents,
            Command::SavedView => tab.scope.is_some(),
            _ => return None,
        })
    }

    /// Shows what is below the folder too, or no longer: all of a tree unfolded, else in one list.
    fn toggle_flat(&mut self, id: Id) {
        if !self.tab().is_tree() {
            let (rules, shop) = (self.rules.clone(), self.engines.shop.clone());
            self.tab_mut().flip_flat(&rules, &shop);
            self.rewatch();
        } else if !self.tab_mut().deep.stop() {
            let path = self.tab().path.clone();
            let open = !self.tab().is_unfolded();
            self.unfold_all(id, &path, open);
        }
    }

    fn go_to_filter(&mut self, id: Id, tx: &mut Tx) {
        // What was clicked last is what one looks for something in.
        if self.inspect.focus == Some(id) {
            self.find_in_preview();
            return;
        }
        // In a history the filter is a search among its commits.
        if !self.filters_history(tx) {
            self.underway.filtering = Some(id);
            tx.focus_when_shown(chrome::filter_key(id), false);
        }
    }

    /// Turns a setting that is on or off, and keeps it.
    pub fn change(&mut self, which: impl Fn(&mut Settings) -> &mut bool) {
        let setting = which(&mut self.settings);
        *setting = !*setting;
        self.keep_settings();
    }

    /// Has things glide, or change at once. Where nothing moved at all, that is changed with it.
    fn toggle_smooth(&mut self) {
        let settings = &mut self.settings;
        settings.smooth_animations = !(settings.animations && settings.smooth_animations);
        settings.animations |= settings.smooth_animations;
        self.keep_settings();
    }

    /// Parts the list into groups. In the style of macOS a list of rows is the tree without groups and
    /// has no arrows with them, as in Finder: one goes into the other by itself.
    fn group_by(&mut self, group: GroupBy) {
        let is_mac = self.look.is_mac();
        let tab = self.tab_mut();
        let (was, mode) = (tab.settings.group, tab.mode());
        match (mode, group == GroupBy::None) {
            (Mode::Tree, false) if is_mac => tab.set_zoom(STOPS[0]),
            (Mode::Details, true) if is_mac && was != GroupBy::None => tab.set_zoom(STOPS[1]),
            _ => {}
        }
        tab.group_by(group);
    }

    /// Shows the list in this size, from rows at 0 to the largest pictures at 1.
    pub fn set_zoom(&mut self, zoom: f32) {
        let tab = self.tab_mut();
        tab.set_zoom(zoom);
        tab.glance = Some(Glance::Cursor);
    }

    fn set_font(&mut self, size: f32) {
        self.settings.font_size = size;
        self.keep_settings();
    }

    fn fold_all(&mut self, close: bool) {
        let tab = self.tab_mut();
        if !tab.view.groups.is_empty() {
            tab.fold_groups(close);
        }
        if tab.is_tree() && close {
            let root = tab.path.clone();
            tab.fold_all(&root);
        }
    }

    /// Asks where the view of this folder is kept.
    fn ask_view(&mut self, tx: &mut Tx) {
        let now = self.tab().scope;
        let mut lines = Lines::new();
        lines.head("Keep this view");
        for (name, scope) in [
            ("Nowhere", None),
            ("For This Folder", Some(SaveScope::ThisFolder)),
            ("For This and All Below", Some(SaveScope::Subfolders)),
        ] {
            let item = Item::act(name).turned(now == scope);
            lines.line(item, move |app, _| app.keep_view(scope));
        }
        lines
            .rule()
            .line(Item::act("Use for Every Folder"), |app, _| {
                let tab = app.panels.now_mut().tab_mut();
                tab.view_is_for_all();
                app.saved.default_view = Some(tab.settings.clone());
                app.keep_saved();
                app.notices
                    .say("Folders without a view of their own open in this one");
            });
        self.open_menu(lines, None, tx);
    }

    /// Keeps the view as it is for the folder in front and whatever `scope` says, or forgets it.
    /// The page of the drives then has the one it begins with, which is nobody's elsewhere.
    fn keep_view(&mut self, scope: Option<SaveScope>) {
        self.view_is_for(scope);
        self.notices.say(match scope {
            None => "The view of this folder is not kept",
            Some(SaveScope::ThisFolder) => "This folder keeps its view",
            Some(SaveScope::Subfolders) => "This folder and all below it keep this view",
        });
    }

    /// The same without a word.
    pub fn view_is_for(&mut self, scope: Option<SaveScope>) {
        let tab = self.tab();
        let first = self.view_of_drives(&tab.path, tab.view_elsewhere());
        let tab = self.panels.now_mut().tab_mut();
        match first.filter(|_| scope.is_none()) {
            Some(first) => tab.view_is_lent(first),
            None => tab.view_is_kept(scope),
        }
        let path = tab.path.clone();
        if let Some(scope) = scope {
            let view = tab.settings.clone();
            self.saved.views.insert(path, SavedView { scope, view });
        } else {
            self.saved.views.remove(&path);
        }
        self.keep_saved();
    }

    /// Opens or closes a folder of the tree.
    pub fn unfold(&mut self, panel: Id, path: &Path, open: bool) {
        if let Some(tab) = self.tab_of_mut(panel) {
            tab.unfold(path, open);
        }
        self.rewatch();
    }

    /// Opens a folder of the tree and everything below it, or folds all of it.
    pub fn unfold_all(&mut self, panel: Id, path: &Path, open: bool) {
        let hidden = self.rules.show_hidden;
        let wake = self.engines.shop.wake.clone();
        if let Some(tab) = self.tab_of_mut(panel) {
            if open {
                tab.unfold_all(path, hidden, &wake);
            } else {
                tab.fold_all(path);
            }
        }
        self.rewatch();
    }

    /// Empties the filter of the panel `id`.
    pub fn clear_filter(&mut self, id: Id, tx: &mut Tx) {
        self.underway.filtering = None;
        if let Some(tab) = self.tab_of_mut(id) {
            tab.drop_filter();
        }
        tx.blur();
    }

    /// Return in the filter: what it found first is opened.
    pub fn filter_done(&mut self, id: Id, tx: &mut Tx) {
        let Some(tab) = self.tab_of_mut(id) else {
            return;
        };
        if tab.is_sifting() {
            self.input.early = Some(Early::Filter(id));
            return;
        }
        let first = tab.view.items.first().filter(|_| tab.is_here());
        if let Some(first) = tab.choice.cursor.or(first.copied()) {
            // It stays in hand once the filter is emptied.
            if !tab.choice.marks.has(first) {
                tab.choice.only(first);
            }
            self.item_activated(id, first, tx);
        }
    }
}
