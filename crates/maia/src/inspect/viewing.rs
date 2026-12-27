//! The pictures of a list one after the other, as large as the window.

mod look;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::say;
use maia_base::{bin, the_bin};
use maia_config::Command;
use maia_fs::kind::Kind;
use maia_fs::tags::LABELS;
use maia_media::calendar::Shot;
use maia_media::camera::{Camera, Original, Place as Frame};
use maia_media::viewer::Viewer;
use maia_ops::Task;
use maia_ops::picture::{self, Turn};
use maia_ops::undo::{Change, Kind as Did};
use maia_ui::{Item, Look, icons};
use rune::{Key, KeyEvent, Tx, WakeKey};

use super::picture::ZOOM;
use super::pictures::time_of;
use crate::app::App;
use crate::keys;
use crate::menus::Where;
use crate::panels::Id;
use crate::popup::Lines;
use crate::tab::Tab;

/// Wakes the window for the next picture, the next frame, and the name going.
const NEXT: WakeKey = WakeKey::new(41);
/// The shortest wait between two rounds while something moves: no screen is faster.
const LEAST: Duration = Duration::from_millis(4);

/// The viewer while it is open.
pub struct Viewing {
    viewer: RefCell<Viewer>,
    /// The panel whose list the pictures are from.
    panel: Id,
    /// The newest change that could be undone when it was opened: that one is not made here.
    before: Option<Change>,
    /// Whether something moved the last time.
    moved: bool,
    /// Whether what lies over the picture was seen the last time.
    stirred: bool,
    /// Pictures that come back from the trash.
    returning: Vec<PathBuf>,
    /// What the picture and the small ones are asked for by.
    serial: u64,
    strip: u64,
    /// Where the picture lies and its size, as it was drawn last.
    drawn: Cell<Option<(Frame, Original)>>,
    pointer: Pointer,
    /// It is dark around pictures, whatever the theme is.
    look: Look,
}

/// What the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pointer {
    Picture,
    /// The row of small pictures, so far across it.
    Row(f32),
    Button,
}

/// Something the viewer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Deed {
    Back,
    On,
    First,
    Last,
    Slides,
    Larger,
    Smaller,
    Fits,
    Pixels,
    Pause,
    Trash,
    Left,
    Right,
    Label(usize),
    Tags,
    Beside,
    Over,
    Undo,
    Close,
}

impl Pointer {
    /// Whether what lies over the picture stays. A button does not go from under the pointer,
    /// unless the pictures change by themselves, when nothing is to be in their way.
    fn holds(self, viewer: &Viewer, now: Instant) -> bool {
        match self {
            Self::Row(_) => true,
            Self::Button if !viewer.is_sliding() => true,
            Self::Button | Self::Picture => viewer.is_stirred(now),
        }
    }

    /// How far across the row of small pictures it is.
    fn across_row(self) -> Option<f32> {
        match self {
            Self::Row(x) => Some(x),
            Self::Picture | Self::Button => None,
        }
    }
}

impl Deed {
    /// What a key stands for.
    fn of(event: &KeyEvent) -> Option<Self> {
        let is_plain = keys::plain(event.mods);
        Some(match &event.key {
            Key::Escape => Self::Close,
            Key::Left if is_plain => Self::Back,
            Key::Right if is_plain => Self::On,
            Key::Home => Self::First,
            Key::End => Self::Last,
            Key::Delete if is_plain => Self::Trash,
            Key::Command('z') => Self::Undo,
            Key::Command(number) => {
                let label = number.to_digit(10)?.checked_sub(1)? as usize;
                (label < LABELS.len()).then_some(Self::Label(label))?
            }
            Key::Text(typed) if is_plain => match typed.as_str() {
                " " => Self::Slides,
                "+" | "=" => Self::Larger,
                "-" => Self::Smaller,
                "0" => Self::Fits,
                "1" => Self::Pixels,
                "k" | "K" => Self::Pause,
                "r" => Self::Right,
                "R" | "l" | "L" => Self::Left,
                "t" | "T" => Self::Tags,
                "c" => Self::Beside,
                "w" | "W" | "C" => Self::Over,
                _ => return None,
            },
            _ => return None,
        })
    }
}

impl Viewing {
    /// The picture that is shown.
    pub fn current(&self) -> Option<Shot> {
        self.viewer.borrow().current().cloned()
    }

    fn zoom(&mut self, factor: f32, point: [f32; 2]) {
        if let Some((frame, of)) = self.drawn.get() {
            self.viewer.get_mut().zoom(factor, point, &frame, of);
        }
    }

    fn toggle_zoom(&mut self) {
        if let Some((frame, of)) = self.drawn.get() {
            self.viewer.get_mut().toggle_zoom(&frame, of);
        }
    }
}

impl App {
    /// Whether the viewer is over the window.
    pub(crate) fn is_viewing(&self) -> bool {
        self.inspect.viewing.is_some()
    }

    /// Looks at the pictures of the list, from the one at the keyboard on.
    pub(crate) fn view_pictures(&mut self) {
        let panel = self.panels.active();
        let tab = self.tab();
        let here = tab.choice.cursor.or_else(|| tab.in_front());
        self.view_from(panel, here);
    }

    /// The same, from the item `here` on. False when there is no picture in the list.
    pub(crate) fn view_from(&mut self, panel: Id, here: Option<u32>) -> bool {
        let Some(tab) = self.tab_of(panel) else {
            return false;
        };
        let place = here.and_then(|id| tab.view.place(id)).unwrap_or(0);
        let (mut shots, mut at) = (Vec::new(), None);
        for (position, id) in tab.view.items.iter().enumerate() {
            let Some(shot) = shot_of(tab, *id) else {
                continue;
            };
            // The first one at or after the keyboard.
            if position >= place && at.is_none() {
                at = Some(shots.len());
            }
            shots.push(shot);
        }
        let budget = self.settings.asset_cache_mb as usize * (1 << 20);
        let at = at.unwrap_or(shots.len().saturating_sub(1));
        let wake = self.engines.bell.wake();
        let Some(viewer) = Viewer::new(shots, at, Instant::now(), budget, wake) else {
            self.notices.say("No pictures here");
            return false;
        };
        let look = Look {
            colors: maia_theme::following("", true).colors(),
            ..Look::clone(&self.look)
        };
        self.over.popup = None;
        self.inspect.viewing = Some(Viewing {
            viewer: RefCell::new(viewer),
            panel,
            before: self.jobs.stack.next_undo().cloned(),
            moved: false,
            stirred: true,
            returning: Vec::new(),
            serial: self.number(),
            strip: self.number(),
            drawn: Cell::new(None),
            pointer: Pointer::Picture,
            look,
        });
        true
    }

    /// The pictures right before and after the keyboard in the list of the panel `id`.
    pub(super) fn pictures_beside(&self, id: Id) -> [Option<Shot>; 2] {
        let Some(tab) = self.tab_of(id) else {
            return [None, None];
        };
        let here = tab.choice.cursor.or_else(|| tab.in_front());
        let here = here.and_then(|id| tab.view.place(id));
        let at = |place: Option<usize>| shot_of(tab, *tab.view.items.get(place?)?);
        [
            at(here.and_then(|here| here.checked_sub(1))),
            at(here.map(|here| here + 1)),
        ]
    }

    /// Closes the viewer. The list goes to the picture that was shown last.
    pub(crate) fn close_viewer(&mut self) {
        self.list_follows();
        if let Some(viewing) = self.inspect.viewing.take() {
            let thumbnails = &self.engines.pictures.thumbnails;
            thumbnails.show(viewing.serial, Vec::new());
            thumbnails.show(viewing.strip, Vec::new());
        }
    }

    /// Puts the keyboard of the list at the picture that is shown.
    fn list_follows(&mut self) {
        let Some(viewing) = &self.inspect.viewing else {
            return;
        };
        let (panel, shot) = (viewing.panel, viewing.current());
        if let Some((tab, shot)) = self.tab_of_mut(panel).zip(shot) {
            tab.choose_path(&shot.path);
        }
    }

    /// A key while the viewer is open. True when it was for that.
    pub(crate) fn viewer_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.inspect.viewing.is_none() {
            return false;
        }
        self.stir_viewer();
        if matches!(event.key, Key::Tab) || event.key == Key::Enter && tx.focused().is_some() {
            return false;
        }
        if let Some(deed) = Deed::of(event) {
            self.do_in_viewer(deed, tx);
            return true;
        }
        // What the window is asked, but nothing for the list behind it.
        let command = keys::chord(event).map(|chord| {
            let clock = tx.clock();
            self.input.pressed.press(&self.keymap, chord, clock)
        });
        if let Some(keys::Meaning::Run(command)) = command {
            match command {
                Command::Quit => tx.request_quit(),
                Command::ViewPictures => self.close_viewer(),
                _ => {}
            }
        }
        true
    }

    /// The pointer moved over the viewer and is on this now.
    pub(crate) fn point_in_viewer(&mut self, pointer: Pointer) {
        self.stir_viewer();
        if let Some(viewing) = &mut self.inspect.viewing {
            viewing.pointer = pointer;
        }
    }

    /// Somebody is there: what is written over the picture shows again.
    pub(crate) fn stir_viewer(&mut self) {
        if let Some(viewing) = &mut self.inspect.viewing {
            viewing.viewer.get_mut().stir(Instant::now());
        }
    }

    fn do_in_viewer(&mut self, deed: Deed, tx: &mut Tx) {
        let now = Instant::now();
        let Some(viewing) = &mut self.inspect.viewing else {
            return;
        };
        let middle = [0.0; 2];
        let viewer = viewing.viewer.get_mut();
        let last = viewer.pictures().len().saturating_sub(1);
        match deed {
            Deed::Back => viewer.step(-1, now),
            Deed::On => viewer.step(1, now),
            Deed::First => viewer.go_to(0, now),
            Deed::Last => viewer.go_to(last, now),
            Deed::Slides => viewer.toggle_slides(now),
            Deed::Larger => viewing.zoom(ZOOM, middle),
            Deed::Smaller => viewing.zoom(1.0 / ZOOM, middle),
            Deed::Fits => viewer.camera = Camera::default(),
            Deed::Pixels => {
                if let Some((frame, of)) = viewing.drawn.get() {
                    viewer.camera = Camera::default();
                    viewer.zoom_to_pixels(&frame, of);
                }
            }
            Deed::Pause => viewer.toggle_animation(),
            Deed::Beside => viewer.toggle_pin(),
            Deed::Over => viewer.toggle_wipe(),
            // One thing at a time, the picture itself last.
            Deed::Close if viewer.compare().is_some() => viewer.toggle_pin(),
            Deed::Close if viewer.is_sliding() => viewer.toggle_slides(now),
            Deed::Close if (viewer.camera.zoom - 1.0).abs() > 1e-3 => {
                viewer.camera = Camera::default();
            }
            Deed::Close => self.close_viewer(),
            Deed::Undo => self.undo_in_viewer(tx),
            Deed::Trash | Deed::Left | Deed::Right | Deed::Label(_) | Deed::Tags => {
                self.change_in_viewer(deed);
            }
        }
        tx.instant();
    }

    /// Does something to the file of the picture that is shown.
    fn change_in_viewer(&mut self, deed: Deed) {
        if self.place() == Where::Trash {
            self.notices
                .say(concat!("Pictures in ", the_bin!(), " can't be changed"));
            return;
        }
        let Some(shot) = self.inspect.viewing.as_ref().and_then(Viewing::current) else {
            return;
        };
        let path = shot.path.to_path_buf();
        match deed {
            Deed::Trash => {
                if let Some(viewing) = &mut self.inspect.viewing {
                    let viewer = viewing.viewer.get_mut();
                    viewer.remove();
                    if viewer.pictures().is_empty() {
                        self.close_viewer();
                    }
                }
                self.trash(vec![path]);
            }
            Deed::Left => self.turn_pictures(vec![path], Turn::Left),
            Deed::Right => self.turn_pictures(vec![path], Turn::Right),
            Deed::Tags => {
                self.list_follows();
                self.open_labels();
            }
            Deed::Label(at) => {
                let Some(label) = LABELS.get(at) else { return };
                let has = self.engines.tags.of(&path).unwrap_or_default();
                if has.iter().any(|tag| tag.eq_ignore_ascii_case(label)) {
                    self.untag(vec![path], label);
                } else {
                    self.tag(vec![path], label);
                }
            }
            _ => {}
        }
    }

    /// Turns pictures where they are, or says why that cannot be done.
    pub(crate) fn turn_pictures(&mut self, pictures: Vec<PathBuf>, way: Turn) {
        if let Err(why) = picture::available(&self.engines.around.tools) {
            self.notices.say(why);
            return;
        }
        if !pictures.iter().all(|path| picture::can_change(path)) {
            self.notices
                .say("Only JPEG, PNG, WebP, BMP, GIF and TIFF pictures can be turned");
            return;
        }
        let again = self.jobs.stack.just_replaced(&pictures);
        let turn = picture::Edit::Turn {
            pictures,
            way,
            again,
        };
        self.start(Task::Picture(turn), None);
    }

    /// Takes back the last change that was made while looking.
    fn undo_in_viewer(&mut self, tx: &mut Tx) {
        let Some(viewing) = &mut self.inspect.viewing else {
            return;
        };
        let newest = self.jobs.stack.next_undo();
        if newest.is_none() || newest == viewing.before.as_ref() {
            self.notices.say("Nothing to undo here");
            return;
        }
        if let Some(Did::Trashed(paths)) = newest.map(|change| &change.kind) {
            viewing.returning.extend(paths.iter().cloned());
        }
        self.run(Command::Undo, tx);
    }

    /// Sees to what the viewer shows. True when something in it is to be drawn anew.
    pub(crate) fn poll_viewer(&mut self, tx: &mut Tx) -> bool {
        let Some(panel) = self.inspect.viewing.as_ref().map(|viewing| viewing.panel) else {
            return false;
        };
        let now = Instant::now();
        let modified = |app: &Self, path: &std::path::Path| {
            let tab = app.tab_of(panel)?;
            let id = tab.listing.find([path]).first().copied()?;
            Some(tab.item(id)?.modified())
        };
        let mut changed = false;
        // A list that is read again has what came back, and when files changed.
        let waits = self
            .inspect
            .viewing
            .as_ref()
            .map(|viewing| viewing.returning.clone());
        for path in waits.into_iter().flatten() {
            if modified(self, &path).is_some()
                && let Some(viewing) = &mut self.inspect.viewing
            {
                viewing.returning.retain(|waits| *waits != path);
                changed |= viewing.viewer.get_mut().restore(&path, now);
            }
        }
        let shot = self.inspect.viewing.as_ref().and_then(Viewing::current);
        let time = shot
            .as_ref()
            .and_then(|shot| modified(self, &shot.path))
            .map(time_of);
        let Some(viewing) = &mut self.inspect.viewing else {
            return changed;
        };
        let viewer = viewing.viewer.get_mut();
        if let Some((shot, time)) = shot.zip(time)
            && shot.modified != time
        {
            viewer.changed(&shot.path, time);
            changed = true;
        }
        let stirred = viewing.pointer.holds(viewer, now);
        changed |= stirred != std::mem::replace(&mut viewing.stirred, stirred);
        let due = viewer.next_in(now);
        if let Some(due) = due {
            tx.wake_after_key(NEXT, due.max(LEAST));
        }
        // What moved is drawn once more after it came to rest, or a trace of it stays.
        let moves = due.is_some_and(|due| due.is_zero());
        changed |= moves || viewing.moved;
        viewing.moved = moves;
        changed
    }

    /// Everything the viewer can do, with the keys for it.
    fn viewer_menu(&mut self, tx: &mut Tx) {
        let Some(viewing) = &self.inspect.viewing else {
            return;
        };
        let viewer = viewing.viewer.borrow();
        let slides = if viewer.is_sliding() {
            "Stop Slideshow"
        } else {
            "Start Slideshow"
        };
        let count = say::count(viewer.pictures().len(), "picture", "pictures");
        drop(viewer);
        let mut lines = Lines::new();
        lines.head(&count);
        let groups: [&[(&str, _, &str, Deed)]; 4] = [
            &[
                (slides, &icons::PLAY, "Space", Deed::Slides),
                ("Compare Beside", &icons::COLUMNS_2, "C", Deed::Beside),
                ("Compare Over", &icons::LAYERS, "W", Deed::Over),
            ],
            &[
                ("Zoom to Fit", &icons::MAXIMIZE, "0", Deed::Fits),
                ("Actual Pixels", &icons::SCAN_SEARCH, "1", Deed::Pixels),
            ],
            &[
                ("Tags…", &icons::TAG, "T", Deed::Tags),
                ("Turn Left", &icons::ROTATE_CCW, "L", Deed::Left),
                ("Turn Right", &icons::ROTATE_CW, "R", Deed::Right),
                (
                    concat!("Move to ", bin!()),
                    &icons::TRASH_2,
                    "Del",
                    Deed::Trash,
                ),
            ],
            &[("Close", &icons::X, "Esc", Deed::Close)],
        ];
        for (at, group) in groups.into_iter().enumerate() {
            if at > 0 {
                lines.rule();
            }
            for (label, icon, keys, deed) in group {
                let item = Item::act(*label)
                    .signed(*icon)
                    .keyed(vec![(*keys).to_owned()]);
                let deed = *deed;
                lines.line(item, move |app: &mut App, tx: &mut Tx| {
                    app.do_in_viewer(deed, tx);
                });
            }
        }
        self.open_menu(lines, None, tx);
    }
}

/// The item `id` of a list, when it can be looked at here.
fn shot_of(tab: &Tab, id: u32) -> Option<Shot> {
    let item = tab.item(id).filter(is_picture)?;
    Some(Shot {
        path: Arc::from(tab.path_of(id)?),
        modified: time_of(item.modified()),
    })
}

/// Whether an item of a list can be looked at here.
pub fn is_picture(item: &maia_fs::listing::Item<'_>) -> bool {
    item.kind() == Kind::Picture && !item.is_folder() && item.special().is_none()
}
