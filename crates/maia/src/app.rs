//! What the window knows, and what happens when something of it changes.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use maia_base::can;
use maia_base::work::lock;
use maia_config::{Keymap, Saved, Session, Settings};
use maia_fs::look::{SaveScope, ViewSettings};
use maia_fs::smart::SmartFolder;
use maia_ui::{Look, icons};
use rune::{Icon, Tx, WakeKey};

use crate::chrome::MenuBar;
use crate::dress::{Calm, Signs, dress};
use crate::engines::{Engines, Surroundings};
use crate::find::Kept;
use crate::frame::Frame;
use crate::git::Git;
use crate::ground::Ground;
use crate::inspect::Inspect;
use crate::jobs::Jobs;
use crate::keep::{self, Keep, Placed};
use crate::later::Later;
use crate::manner::{self, Told};
use crate::notice::Notices;
use crate::options::Part;
use crate::page::Pages;
use crate::panel::Panel;
use crate::panels::{Id, Panels};
use crate::place;
use crate::places::Places;
use crate::places::drives::Way;
use crate::places::picker::{self, Picking};
use crate::places::share_sign;
use crate::places::volumes::Volume;
use crate::quit::Quitting;
use crate::setup::Setup;
use crate::sidebar::Sidebar;
use crate::start::Requests;
use crate::state::{Input, Over, Underway};
use crate::tab::{Moment, Rules, Tab};
use crate::terminal::Terminal;
use crate::views::Views;

/// Wakes the window for a list that is worked out again in a moment.
const LISTS: WakeKey = WakeKey::new(1);
/// Wakes it to write down what has changed.
const KEEP: WakeKey = WakeKey::new(2);
/// Wakes it for keys that are the start of others, when no other follows.
const KEYS: WakeKey = WakeKey::new(4);

/// The state of a window.
pub struct App {
    /// What the person set.
    pub settings: Settings,
    /// What Maia remembers.
    pub saved: Saved,
    /// Keys and what they do.
    pub keymap: Keymap,
    /// What finding things keeps.
    pub find: Kept,
    /// What the keyboard and the pointer are in the middle of.
    pub input: Input,
    /// Colours and choices for what is drawn.
    pub look: Rc<Look>,
    /// What works in the background.
    pub engines: Engines,
    /// The panels.
    pub panels: Panels,
    /// The sidebar.
    pub sidebar: Sidebar,
    /// What is said at the foot of the window.
    pub notices: Notices,
    /// What is open over the window.
    pub over: Over,
    /// What the person has begun in the lists.
    pub underway: Underway,
    /// Changes to files.
    pub jobs: Jobs,
    /// How the window closes.
    pub quitting: Quitting,
    /// What else is done to files.
    pub files: crate::files::Files,
    /// What is shown of single files.
    pub inspect: Inspect,
    /// What has to be written down.
    pub keep: Keep,
    /// Where the window is.
    pub placed: Placed,
    /// The terminal under the files.
    pub terminal: Terminal,
    /// How pages stand beside lists.
    pub pages: Pages,
    /// What later launches and other programs ask.
    pub requests: Requests,
    /// What the menus at the top of the screen say.
    pub menu_bar: MenuBar,
    /// Drives and other places, and what is under way with them.
    pub places: Places,
    /// What the columns, and pictures by day, keep besides the tabs.
    pub views: Views,
    /// The question for a file that this window is there for.
    pub picking: Option<Picking>,
    /// How Maia stands to this computer.
    pub setup: Setup,
    /// The part of Options that was shown last.
    pub options_part: Part,
    /// Programs being started, and what went wrong with it.
    pub launching: Vec<Receiver<Option<String>>>,
    /// Work whose answers are waited for.
    pub later: Later,
    /// What is known of git, and done with it.
    pub git: Git,
    /// Tabs that were closed, the last one last.
    pub closed: Vec<Tab>,
    /// What is the same in every list.
    pub rules: Rules,
    /// The font of the person's own that words are drawn in, as the settings have it.
    pub font: (String, bool),
    /// The signs on buttons.
    pub signs: Signs,
    /// What the window lies on.
    pub ground: Ground,
    /// What else of the desktop's choices the look follows.
    pub(crate) told: Told,
    /// Whether the system asks for less movement.
    pub(crate) calm: Calm,
    /// How much larger the text of all programs is, as the view was told last.
    pub(crate) text_scale: Cell<f32>,
    /// Whether the desktop is dark.
    pub dark: bool,
    /// What was known of files at the last frame.
    pub learned: u64,
    /// When the engines were last asked, on the window's clock.
    polled: f64,
    /// The last number given to a tab or a panel.
    last_id: u64,
}

/// Tabs kept after they were closed.
const CLOSED: usize = 30;

impl App {
    /// A window on `places`, or on what the last one had when there are none.
    pub fn open(around: Surroundings, places: &[PathBuf]) -> Self {
        let files = keep::Files::load(&around);
        let settings = manner::read(&files.settings.value);
        let saved = files.saved.value.clone();
        let damage = files.damage();
        let session = Session::load(&around.state);
        let engines = Engines::new(around);
        let rules = rules(&settings, &saved, &engines);
        let (view, _) = saved.view_for(Path::new("/"));
        let first = Tab::new(1, view, &engines.shop.wake, engines.read_archive());
        let git = Git::new(&engines);
        let mut app = Self {
            keymap: manner::keymap(&settings),
            find: Kept::default(),
            input: Input {
                carries_by_box: can::CARRY_BY_BOX,
                ..Input::default()
            },
            look: Rc::new(dress(&settings, session.dark)),
            panels: Panels::new(Panel::new(2, first)),
            sidebar: Sidebar::new(&session),
            notices: Notices::default(),
            over: Over::default(),
            underway: Underway::default(),
            jobs: Jobs::new(&engines),
            files: crate::files::Files::default(),
            inspect: Inspect::new(engines.around.tools.clone(), engines.bell.wake()),
            font: Default::default(),
            signs: Signs::default(),
            ground: Ground::default(),
            told: Told::default(),
            calm: Calm::default(),
            text_scale: Cell::new(1.0),
            keep: Keep::new(files, session.clone(), places.is_empty()),
            placed: Placed::default(),
            terminal: Terminal::new(
                engines.around.shell.clone(),
                engines.bell.wake(),
                session.terminal_height,
            ),
            pages: Pages::new(session.page_share, session.page_fills),
            requests: Requests::default(),
            menu_bar: MenuBar::default(),
            places: Places::default(),
            views: Views::default(),
            picking: None,
            setup: Setup::default(),
            options_part: Part::default(),
            launching: Vec::new(),
            quitting: Quitting::default(),
            later: Later::default(),
            git,
            closed: Vec::new(),
            rules,
            dark: session.dark,
            learned: 0,
            polled: 0.0,
            last_id: 2,
            settings,
            saved,
            engines,
        };
        for words in damage {
            app.notices.complain(words);
        }
        app.settings_known();
        app.engines.learn_programs();
        app.open_window(&session, places);
        app.sidebar.look(&app.engines);
        app.follow_meaning();
        app
    }

    fn open_window(&mut self, session: &Session, places: &[PathBuf]) {
        use maia_config::settings::Startup;
        self.placed = Placed::of(session);
        if places.is_empty()
            && self.settings.startup == Startup::LastSession
            && let Some(layout) = &session.layout
            && self.wear_layout(layout)
        {
            return;
        }
        if let Startup::Layout(name) = &self.settings.startup
            && places.is_empty()
            && let Some(layout) = self.saved.layouts.get(name).cloned()
            && self.wear_layout(&layout)
        {
            self.placed.take_size(&layout);
            return;
        }
        let id = self.panels.active();
        if places.is_empty() {
            let to = match &self.settings.startup {
                Startup::Computer => place::COMPUTER.into(),
                Startup::Custom(path) => path.clone(),
                _ => self.engines.around.folders.home.clone(),
            };
            return self.go(id, Moment::new(to));
        }
        self.open_places(id, places);
    }

    /// A number no other tab or panel of this window has.
    pub fn number(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    // Tabs and panels.

    /// The tab in front of the panel with the keyboard.
    pub fn tab(&self) -> &Tab {
        self.panels.now().tab()
    }

    /// The same, to change it.
    pub fn tab_mut(&mut self) -> &mut Tab {
        self.panels.now_mut().tab_mut()
    }

    /// The tab in front of the panel `id`.
    pub fn tab_of(&self, id: Id) -> Option<&Tab> {
        self.panels.get(id).map(Panel::tab)
    }

    /// The same, to change it.
    pub fn tab_of_mut(&mut self, id: Id) -> Option<&mut Tab> {
        self.panels.get_mut(id).map(Panel::tab_mut)
    }

    /// The view that belongs to `to` in the panel `id`, when it has one.
    pub fn view_of(&self, to: &Moment, id: Id) -> Option<(ViewSettings, Option<SaveScope>)> {
        match &to.smart {
            Some(smart) if smart.id == maia_fs::smart::TIMELINE => {
                let now = self.tab_of(id).map(|tab| tab.own_view().clone());
                let view = maia_fs::smart::timeline_view(now.unwrap_or_default());
                Some((view, None))
            }
            Some(_) => None,
            None => self.saved.saved_view_for(&to.path).or_else(|| {
                let now = self.tab_of(id)?.view_elsewhere();
                Some((self.view_of_drives(&to.path, now)?, None))
            }),
        }
    }

    /// Shows `to` in the tab in front of the panel `id`.
    pub fn go(&mut self, id: Id, to: Moment) {
        let to = self.past_the_bins(to);
        if self.opens_otherwise(&to.path, id, Way::Here) {
            return;
        }
        let view = self.view_of(&to, id);
        let Some(panel) = self.panels.get_mut(id) else {
            return;
        };
        panel
            .tab_mut()
            .go(to, view, &self.rules, &self.engines.shop);
        self.arrived(id);
    }

    /// Goes `steps` places back in the panel `id`, or forward.
    pub fn travel(&mut self, id: Id, back: bool, steps: usize) {
        let to = self.tab_of_mut(id).and_then(|tab| {
            let now = tab.moment();
            if back {
                tab.past.back(now, steps)
            } else {
                tab.past.forward(now, steps)
            }
        });
        let Some(mut to) = to else { return };
        // A smart folder that was changed since looks for what it does now.
        let now = to.smart.as_ref().map(|smart| smart.id);
        if let Some(smart) = now.and_then(|id| self.smart_of(id)) {
            to.path.clone_from(&smart.root);
            to.smart = Some(smart);
        }
        let view = self.view_of(&to, id);
        if let Some(panel) = self.panels.get_mut(id) {
            let tab = panel.tab_mut();
            tab.arrive(to, view, &self.rules, &self.engines.shop);
        }
        self.arrived(id);
    }

    fn arrived(&mut self, id: Id) {
        let Some(tab) = self.tab_of(id) else { return };
        let path = tab.path.clone();
        if place::is_computer(&path) {
            self.sidebar.look(&self.engines);
        }
        if !place::is_drawn(&path) && self.settings.tracks_recents() {
            self.sidebar.has_gone = true;
            let now = maia_base::time::now().cast_unsigned();
            maia_config::visits::note(&mut self.saved.visits, &path, now);
            self.keep_saved();
        }
        self.turn_strip(id);
        self.rewatch();
    }

    /// The view of a new tab beside the one in front of the panel `id`, before it goes anywhere:
    /// never one that a place has for itself, which the new tab would take along for good.
    fn settings_beside(&self, id: Id) -> ViewSettings {
        let tab = self.tab_of(id);
        tab.map(|tab| tab.view_elsewhere().clone())
            .unwrap_or_default()
    }

    /// Opens a tab on `to` in the panel `id`.
    pub fn new_tab(&mut self, id: Id, to: Moment, show: bool) {
        let to = self.past_the_bins(to);
        if self.opens_otherwise(&to.path, id, Way::Tab(show)) {
            return;
        }
        let number = self.number();
        let view = self.view_of(&to, id);
        let settings = self.settings_beside(id);
        let mut tab = Tab::new(
            number,
            settings,
            &self.engines.shop.wake,
            self.engines.read_archive(),
        );
        tab.go(to, view, &self.rules, &self.engines.shop);
        if let Some(panel) = self.panels.get_mut(id) {
            panel.insert(tab, None, show);
        }
        self.rewatch();
    }

    /// Closes the tab at `at` of the panel `id`, and with it the panel when it was its last. The
    /// last of all makes room for the home folder: a window has something in it.
    pub fn close_tab(&mut self, id: Id, at: usize) {
        if self.panels.count() == 1 && self.panels.now().tabs().len() == 1 {
            let home = self.engines.around.folders.home.clone();
            self.new_tab(id, Moment::new(home), true);
        }
        let Some(panel) = self.panels.get_mut(id) else {
            return;
        };
        match panel.take(at) {
            Some(tab) => self.note_closed([tab]),
            None => self.close_panel(id),
        }
        self.rewatch();
    }

    /// Keeps `tabs` to open them again.
    pub fn note_closed(&mut self, tabs: impl IntoIterator<Item = Tab>) {
        self.closed.extend(tabs.into_iter().map(|mut tab| {
            tab.leave_sight();
            tab
        }));
        let over = self.closed.len().saturating_sub(CLOSED);
        self.closed.drain(..over);
    }

    /// Opens a panel on `to` at an edge of the panel `id`.
    pub fn split(&mut self, id: Id, to: Moment, edge: crate::panels::Edge) {
        let to = self.past_the_bins(to);
        if self.opens_otherwise(&to.path, id, Way::Split(edge)) {
            return;
        }
        let (tab, panel) = (self.number(), self.number());
        let view = self.view_of(&to, id);
        let settings = self.settings_beside(id);
        let mut tab = Tab::new(
            tab,
            settings,
            &self.engines.shop.wake,
            self.engines.read_archive(),
        );
        tab.go(to, view, &self.rules, &self.engines.shop);
        self.panels.split(id, Panel::new(panel, tab), edge);
        self.rewatch();
    }

    /// Lays out panels and tabs as `layout` has them; false when it is not whole.
    pub fn wear_layout(&mut self, layout: &maia_config::session::Layout) -> bool {
        use crate::panels::Tree;
        if !layout.is_whole() {
            return false;
        }
        let ids: Vec<Id> = layout.panels.iter().map(|_| self.number()).collect();
        let mut panels = Vec::new();
        for (saved, id) in layout.panels.iter().zip(&ids) {
            let mut tabs = Vec::new();
            for old in &saved.tabs {
                let number = self.number();
                let mut tab = Tab::new(
                    number,
                    old.view.clone(),
                    &self.engines.shop.wake,
                    self.engines.read_archive(),
                );
                tab.pinned = old.pinned;
                let smart = old
                    .smart
                    .and_then(|id| maia_fs::smart::by_id(&self.saved.smart, &self.saved.tags, id));
                let to = smart.map_or_else(
                    || Moment {
                        flat: old.flatten,
                        ..Moment::new(old.path.clone())
                    },
                    Moment::found,
                );
                // The Timeline had its look when it was left.
                let view = to.smart.is_none().then(|| {
                    let kept = self.saved.saved_view_for(&to.path);
                    kept.or_else(|| Some((self.view_of_drives(&to.path, &old.view)?, None)))
                });
                let view = view.flatten();
                tab.go(to, view, &self.rules, &self.engines.shop);
                tab.put_back();
                tabs.push(tab);
            }
            let mut tabs = tabs.into_iter();
            let Some(first) = tabs.next() else {
                return false;
            };
            let mut panel = Panel::new(*id, first);
            for tab in tabs {
                panel.insert(tab, Some(usize::MAX), false);
            }
            panel.show(saved.active);
            panel.inspector = saved.inspector;
            panels.push(panel);
        }
        let laid = Tree::read(&layout.tree, &ids)
            .zip(ids.get(layout.active))
            .and_then(|(tree, active)| Panels::laid(tree, panels, *active));
        let Some(laid) = laid else { return false };
        self.panels = laid;
        self.rewatch();
        true
    }

    /// The window as it is, to open it again.
    pub fn layout(&self) -> Option<maia_config::session::Layout> {
        use maia_config::session;
        let ids = self.panels.tree.leaves();
        let panels = ids
            .iter()
            .filter_map(|id| self.panels.get(*id))
            .map(|panel| session::Panel {
                tabs: panel.tabs().iter().map(keep::tab).collect(),
                active: panel.front(),
                inspector: panel.inspector,
            });
        Some(session::Layout {
            tree: self.panels.tree.saved(&ids)?,
            panels: panels.collect(),
            active: ids.iter().position(|id| *id == self.panels.active())?,
            window_size: None,
            window_position: None,
            window_scale: None,
            maximized: false,
        })
    }

    // Settings.

    /// The settings have changed: everything that depends on them follows.
    pub fn settings_changed(&mut self) {
        self.settings_known();
        self.keymap = manner::keymap(&self.settings);
        self.look = Rc::new(self.dressed(self.theme()));
        self.rules_changed();
        self.follow_meaning();
    }

    fn settings_known(&mut self) {
        // It works on other threads, where nothing is known of a style.
        let mut known = self.settings.clone();
        let is_mac = manner::worn(&self.settings) == maia_ui::Style::Mac;
        known.folder_sizes = manner::adds_up(&known);
        known.mac_style = is_mac;
        *lock(&self.engines.knowledge.settings) = Arc::new(known);
        if self.sidebar.name_system(is_mac) {
            self.drives_changed();
        }
        self.pictures_known();
    }

    /// What lists show has changed for all of them.
    pub fn rules_changed(&mut self) {
        let pick = self.rules.pick.take();
        self.rules = Rules {
            pick,
            ..rules(&self.settings, &self.saved, &self.engines)
        };
        for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
            tab.refresh();
        }
        self.views.refresh();
    }

    // What is drawn.

    /// Where the parts of a window of `size` lie.
    pub fn frame(&self, size: (f32, f32)) -> Frame {
        let side = self.sidebar.open.then_some(self.sidebar.width);
        let under = self.terminal.is_open().then_some(self.terminal.height);
        let (wide, high) = size;
        if self.look.is_mac() {
            let foot = self.picking.as_ref().map_or(0.0, |_| picker::HIGH);
            let has_tabs = |id| {
                let panel = self.panels.get(id);
                panel.is_some_and(|panel| panel.tabs().len() > 1)
            };
            let size = (wide, (high - foot).max(0.0));
            return Frame::of_macos(size, side, under, &self.panels.tree, has_tabs);
        }
        // The answer to a question for a file stands below everything.
        if self.picking.is_none() {
            return Frame::new(size, side, under, &self.panels.tree);
        }
        let foot = picker::HIGH - maia_ui::style::GAP;
        let mut frame = Frame::new((wide, high - foot), side, under, &self.panels.tree);
        if let Some(side) = &mut frame.side {
            side.h -= maia_ui::style::GAP;
        }
        frame
    }

    /// The sign of what a tab shows.
    pub fn icon_of(&self, tab: &Tab) -> &'static Icon {
        if let Some(page) = tab.page.as_ref().filter(|_| tab.hides_list()) {
            return page.icon();
        }
        self.icon_of_place(&tab.path, tab.smart.as_ref())
    }

    /// The sign of a place, or of the smart folder that looks in it.
    pub fn icon_of_place(&self, path: &Path, smart: Option<&SmartFolder>) -> &'static Icon {
        match smart {
            Some(smart) if !smart.tag.is_empty() => &icons::TAG,
            Some(smart) if smart.id == maia_fs::smart::TIMELINE => &icons::CLOCK,
            Some(_) => &icons::FOLDER_SEARCH,
            None => self.icon_of_path(path),
        }
    }

    /// The sign of a place.
    pub fn icon_of_path(&self, path: &Path) -> &'static Icon {
        let place = self.sidebar.places.iter().find(|place| place.path == path);
        let drive = || self.volume_at(path).map(Volume::icon);
        let share = || self.share_at(path).map(|it| share_sign(it.kind));
        let bin = || self.engines.around.bin.around(path) == Some(path);
        place
            .map(|place| place.icon)
            .or_else(share)
            .or_else(drive)
            .or_else(|| bin().then_some(&icons::TRASH_2))
            .or_else(|| place::is_github(path).then_some(&icons::GLOBE))
            .unwrap_or(&icons::FOLDER)
    }

    // What the engines found.

    /// Watches the folders that are on screen now. Those of tabs that came to the front are read
    /// again: nobody was told what happened in them.
    pub fn rewatch(&mut self) {
        let wanted: HashSet<PathBuf> = self
            .panels
            .iter()
            .flat_map(|panel| panel.tab().watched())
            .chain(self.views.watched())
            .cloned()
            .collect();
        let wanted = wanted
            .into_iter()
            .chain(self.git.watched().iter().cloned())
            .chain(self.kept_in())
            .chain([self.engines.around.state.clone()])
            .collect();
        self.engines.watch.set(&wanted);
        self.views.rewatched(&self.rules, &self.engines.shop);
        for panel in self.panels.iter_mut() {
            let front = panel.front();
            for (at, tab) in panel.tabs_mut().iter_mut().enumerate() {
                if at == front {
                    tab.in_sight(&self.rules, &self.engines.shop);
                } else {
                    tab.leave_sight();
                }
            }
        }
    }

    /// Asks every engine for what is new. True when something on screen has changed.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let seconds = (clock - self.polled).clamp(0.0, 0.1) as f32;
        self.polled = clock;
        let mut changed = self.poll_watch();
        self.engines.totals.poll();
        let learned = self.engines.knowledge.generation();
        if learned != std::mem::replace(&mut self.learned, learned) {
            changed = true;
            for tab in self.panels.iter_mut().map(Panel::tab_mut) {
                if tab.leans_on_facts() {
                    tab.refresh();
                }
            }
        }
        changed |= self.poll_places(tx);
        let (new, due) = self.poll_tabs();
        changed |= new | self.poll_astray();
        if let Some(due) = due {
            tx.wake_after_key(LISTS, due);
        }
        if new && !self.look.smooth {
            // A list is there or it is not: rows do not fly in. Where parts of the window glide,
            // the lists are told so by themselves.
            tx.instant();
        }
        changed |= self.poll_pictures(tx.scale());
        changed |= self.poll_inspect(tx);
        changed |= self.poll_viewer(tx);
        changed |= self.poll_hands(tx);
        changed |= self.poll_git(tx);
        changed |= self.poll_views(tx);
        changed |= self.poll_work(tx);
        changed |= self.poll_files(tx);
        changed |= self.poll_band(seconds, tx);
        changed |= self.poll_appearance();
        changed |= self.poll_calm();
        changed |= self.poll_ground(tx);
        self.poll_font(tx);
        self.poll_view_of_drives();
        changed |= self.poll_signs();
        changed |= self.poll_launched();
        changed |= self.poll_terminal(clock, tx);
        changed |= self.poll_requests(tx);
        self.poll_picker(tx);
        self.poll_title(tx);
        self.reveal_tabs(tx);
        changed |= self.poll_later(tx);
        changed |= self.poll_menu(clock);
        changed |= self.poll_pages(tx);
        changed |= self.poll_dialog(tx);
        changed |= self.poll_early(tx);
        changed |= self.poll_held(tx);
        changed |= self.poll_daily(tx);
        changed |= self.notices.poll(self.is_covered(), self.is_asking(), tx);
        changed |= self.poll_hints(tx);
        changed |= self.poll_pressed(clock, tx);
        changed |= self.input.pressed.forget(clock);
        if let Some(due) = self.input.pressed.due() {
            tx.wake_at_key(KEYS, due);
        }
        let (new, due) = self.poll_keep(clock);
        changed |= new;
        if let Some(due) = due {
            tx.wake_at_key(KEEP, due);
        }
        self.poll_glances(tx);
        self.poll_name_next(tx);
        // After all that takes answers in.
        changed |= self.poll_quit(tx);
        self.poll_menu_bar(clock, tx);
        changed
    }

    /// Says what could not be opened.
    fn poll_launched(&mut self) -> bool {
        let mut wrong = Vec::new();
        self.launching.retain(|answer| match answer.try_recv() {
            Ok(why) => {
                wrong.extend(why);
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        });
        for why in &wrong {
            self.notices.complain(why);
        }
        !wrong.is_empty()
    }

    pub fn poll_watch(&mut self) -> bool {
        let changes = self.engines.watch.poll();
        if !changes.folders.is_empty() {
            self.stirred();
        }
        let kept = self.kept_in();
        for folder in &changes.folders {
            if kept.contains(folder) {
                self.kept_elsewhere();
            }
            if *folder == self.engines.around.state {
                self.jobs.look();
            }
            for tab in self.panels.iter_mut().flat_map(Panel::tabs_mut) {
                tab.changed(folder, &self.rules, &self.engines.shop);
            }
            let (rules, shop) = (&self.rules, &self.engines.shop);
            self.views.changed(folder, rules, shop);
            self.engines.totals.forget(folder);
            self.repository_changed(folder);
            self.trash_changed(folder);
        }
        for file in &changes.files {
            self.engines.tags.forget(file);
            self.engines.origins.forget(file);
            self.engines.knowledge.insides.forget(file);
            self.engines.knowledge.colours.forget(file);
        }
        false
    }

    /// Takes in what tabs read. Whether one in front has changed, and how soon one wants to be
    /// asked again.
    pub fn poll_tabs(&mut self) -> (bool, Option<Duration>) {
        let (mut changed, mut due, mut opened) = (false, None, false);
        for panel in self.panels.iter_mut() {
            let front = panel.front();
            for (at, tab) in panel.tabs_mut().iter_mut().enumerate() {
                let new = tab.poll(&self.rules, &self.engines.shop);
                changed |= new && at == front;
                opened |= tab.deep.has_ended() | tab.take_new_bins();
                due = due.into_iter().chain(tab.due_in()).min();
            }
        }
        if opened {
            self.rewatch();
        }
        (changed, due)
    }
}

fn rules(settings: &Settings, saved: &Saved, engines: &Engines) -> Rules {
    let recent = settings
        .recents_on_top
        .then(|| saved.recents.iter().cloned().collect());
    Rules {
        show_hidden: settings.show_hidden,
        show_system: settings.show_system,
        folders: manner::folders(settings),
        other_disks: settings.cross_filesystems,
        pinned: Arc::new(saved.pinned.iter().cloned().collect()),
        recent: Arc::new(recent.unwrap_or_default()),
        pick: None,
        facts: Arc::clone(&engines.knowledge) as _,
        tags: Arc::clone(&engines.tags),
        trash: engines.around.bin.clone(),
        skip: Arc::new(maia_find::builds::is_output),
    }
}
