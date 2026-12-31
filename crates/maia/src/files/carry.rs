//! Files being dragged: from list to list, onto folders, tabs and places, and to other programs
//! and from them.
//!
//! A drag in the window is the framework's, and becomes one of the desktop's when it leaves. One
//! with the right button is followed here, since only this ends in a menu.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::can;
use maia_base::mounts::{self, Mount};
use maia_fs::kind::Kind;
use maia_fs::listing::Item;
use maia_ops::Trash;
use maia_ui::{Item as Line, icons, line, style};
use rune::{
    Drag, DragItem, DragOperation, DragPayload, DropFeedback, El, Mods, PayloadDragOutcome, Phase,
    Pick, Picked, PointerButton, PointerEvent, Tx, WakeKey,
};

use super::bring::Way;
use super::common::{name, sign, what};
use crate::app::App;
use crate::ask::Ask;
use crate::keys;
use crate::list::item_with_key;
use crate::panels::Id;
use crate::place;
use crate::pointer::Carried;
use crate::popup::{Hook, Lines};
use crate::tab::Tab;

/// How long files are held over a tab before it comes to the front.
const SPRING: Duration = Duration::from_millis(600);
const SPRINGS: WakeKey = WakeKey::new(21);
/// How long after the end of a drag the drop may be heard of that ended it. Files that come later are
/// another program's, even if they are the same.
const LATE: Duration = Duration::from_secs(1);
/// Points the pointer moves with the right button down before it carries something.
const SLACK: f32 = 6.0;
/// Points from where it was picked up within which nothing is let go: that was a click that slipped.
/// The press may have brought something else under the pointer meanwhile, as a card that is drawn
/// out does.
const SLIP: f32 = 16.0;
/// Where what is carried is drawn, from the pointer.
const BESIDE: [f32; 2] = [14.0, 10.0];

/// What files can be let go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// They come into this folder.
    Folder(PathBuf),
    /// The folder of this tab. The tab comes to the front when they are held over it.
    Tab(u64, PathBuf),
    /// They are opened with this program.
    Program(PathBuf),
    /// They get this tag.
    Tag(String),
    /// Folders among them become bookmarks.
    Bookmarks,
    /// They are kept at hand.
    Shelf,
}

impl Target {
    fn folder(&self) -> Option<&Path> {
        match self {
            Self::Folder(path) | Self::Tab(_, path) => Some(path),
            _ => None,
        }
    }
}

/// What letting go would do.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Over {
    target: Arc<Target>,
    /// How things come into a folder; nothing when they are there already.
    way: Option<Way>,
}

/// Files on their way.
pub struct Carry {
    paths: Arc<[PathBuf]>,
    /// They come from this window, not from another program.
    own: bool,
    /// It is one, and known to be a folder.
    is_folder: bool,
    /// They were picked up in this window, and other programs can have them.
    goes_out: bool,
    /// Where they were picked up, when that was in this window.
    from: Option<[f32; 2]>,
    mounts: Vec<Mount>,
    bin: Trash,
    over: Option<Over>,
    /// Since when they are over that.
    since: Instant,
    /// Where the pointer is, when it is the right button that carries them.
    right: Option<[f32; 2]>,
    /// When the drag of the system ended that they left the window with.
    ended: Option<Instant>,
}

/// A press of the right button on an item, which may become a drag.
pub struct Held {
    panel: Id,
    /// By its place on the disk: numbers are given anew when the folder is read again.
    item: PathBuf,
    at: [f32; 2],
}

impl Carry {
    fn new(app: &App, paths: Arc<[PathBuf]>, own: bool) -> Self {
        Self {
            paths,
            own,
            is_folder: false,
            goes_out: false,
            from: None,
            bin: app.engines.around.bin.clone(),
            mounts: mounts::all(),
            over: None,
            since: Instant::now(),
            right: None,
            ended: None,
        }
    }

    /// What was picked up in this window.
    fn picked_up(app: &App, carried: &Carried) -> Self {
        Self {
            is_folder: carried.is_folder,
            goes_out: carried.is_real,
            ..Self::new(app, carried.paths.as_slice().into(), true)
        }
    }

    /// Whether the pointer at `at` has carried them anywhere yet.
    fn is_meant(&self, at: PointerEvent) -> bool {
        self.from
            .is_none_or(|[x, y]| (at.window_x - x).hypot(at.window_y - y) >= SLIP)
    }

    /// Whether `path` is on the drive that all of them are on.
    fn on_one_drive(&self, path: &Path) -> bool {
        let there = mounts::top(&self.mounts, path);
        self.paths
            .iter()
            .all(|path| mounts::top(&self.mounts, path) == there)
    }

    /// How they come into `folder` with the keys `mods` held.
    fn way(&self, folder: &Path, mods: Mods) -> Option<Way> {
        let is_trash = self.bin.holds(folder);
        let way = match keys::dragging(mods) {
            // Whoever wants to keep the originals does not want this.
            (true, _) if is_trash => return None,
            (false, _) if is_trash => Way::Move,
            (true, true) => Way::Link,
            (false, true) => Way::Move,
            // What another program has is its own: it keeps it unless told otherwise.
            (false, false) if self.own && self.on_one_drive(folder) => Way::Move,
            (true | false, false) => Way::Copy,
        };
        let there = self.paths.iter().all(|path| path.parent() == Some(folder));
        (way != Way::Move || !there).then_some(way)
    }
}

/// Whether `paths` can be let go on `target`.
fn takes(target: &Target, paths: &[PathBuf]) -> bool {
    match target {
        Target::Folder(folder) | Target::Tab(_, folder) => {
            !place::is_drawn(folder)
                && place::unmounted(folder).is_none()
                && !paths.iter().any(|path| folder.starts_with(path))
        }
        Target::Program(program) => !paths.contains(program),
        Target::Tag(_) | Target::Bookmarks | Target::Shelf => true,
    }
}

/// `el`, where files can be let go for `target`.
pub fn lands(app: &App, el: El, target: Target) -> El {
    let target = Arc::new(target);
    let over = app
        .files
        .carry
        .as_ref()
        .and_then(|carry| carry.over.as_ref());
    let c = &app.look.colors;
    let is_over = over.is_some_and(|over| over.target == target && does(over));
    let el = if is_over {
        el.fill(c.accent.alpha(0.14)).border(1.5, c.accent)
    } else {
        el
    };
    let (accept, hover, enter, moved, feed, land) = (
        Arc::clone(&target),
        Arc::clone(&target),
        Arc::clone(&target),
        Arc::clone(&target),
        Arc::clone(&target),
        Arc::clone(&target),
    );
    el.data(Arc::clone(&target))
        .accepts_payload(move |_: &App, payload| {
            let carried = payload.downcast_ref::<Carried>();
            carried.is_some_and(|carried| takes(&accept, &carried.paths))
        })
        .on_payload_hover(move |app: &mut App, hovers, tx: &mut Tx| {
            let carry = app.files.carry.as_ref();
            let is_meant = hovers
                .point()
                .zip(carry)
                .is_none_or(|(at, it)| it.is_meant(at));
            app.carry_over(&hover, hovers.over() && is_meant, tx.mods(), tx);
        })
        .on_payload_drop_as(move |app: &mut App, _: &Carried, at, tx: &mut Tx| {
            if app.files.carry.as_ref().is_some_and(|it| it.is_meant(at)) {
                app.carry_over(&land, true, tx.mods(), tx);
                app.let_go(tx);
            }
        })
        .on_drop_hover(move |app: &mut App, on, tx: &mut Tx| {
            if on {
                app.carry_in(tx);
            }
            app.carry_over(&enter, on, tx.drag_mods(), tx);
        })
        .on_drop_move(move |app: &mut App, _, tx: &mut Tx| {
            app.carry_over(&moved, true, tx.drag_mods(), tx);
        })
        .drop_feedback(move |app: &App, info| {
            let away = || app.files.away.as_ref().filter(|_| app.is_own(info.paths()));
            let Some(carry) = app.files.carry.as_ref().or_else(away) else {
                return DropFeedback::copy();
            };
            if !takes(&feed, info.paths()) {
                return DropFeedback::none();
            }
            match feed.folder().map(|folder| carry.way(folder, info.mods())) {
                Some(Some(Way::Move)) => DropFeedback::move_files(),
                Some(Some(Way::Link)) => DropFeedback::link(),
                Some(None) => DropFeedback::none(),
                Some(Some(Way::Copy)) | None => DropFeedback::copy(),
            }
        })
        .on_drop_files(move |app: &mut App, paths, tx: &mut Tx| {
            let own = app.is_own(paths);
            app.files.carry = Some(Carry::new(app, paths.into(), own));
            app.carry_over(&target, takes(&target, paths), tx.drag_mods(), tx);
            app.let_go(tx);
        })
}

/// `el`, the item `id` of `tab`, where files can be let go when it is a folder or a program.
pub fn lands_on_item(app: &App, tab: &Tab, id: u32, item: &Item<'_>, el: El) -> El {
    let is_program = || item.kind() == Kind::Program || item.name().ends_with(b".desktop");
    let el = super::sides::marked(app, tab, item, el);
    let target = if item.is_folder() {
        Target::Folder
    } else if tab.is_real() && is_program() {
        Target::Program
    } else {
        return el;
    };
    match tab.path_of(id) {
        Some(path) => lands(app, el, target(path)),
        None => el,
    }
}

/// `el`, the list of `panel`, where files come into its folder and from which the right button
/// carries them.
pub fn lands_in_list(app: &App, panel: Id, tab: &Tab, el: El) -> El {
    let el = el.pointer_buttons([PointerButton::Secondary]).on_drag(
        move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
            if tx.button() == PointerButton::Secondary {
                app.right_drag(panel, drag, tx);
            }
        },
    );
    if tab.smart.is_some() || place::is_drawn(&tab.path) {
        return el;
    }
    lands(app, el, Target::Folder(tab.path.clone()))
}

/// `el`, which carries the item `id` of `panel` when it is dragged, or all that is chosen with it.
pub fn carries(el: El, panel: Id, id: u32) -> El {
    carries_what(el, move |app| app.carried(panel, id))
}

/// `el`, which carries what `what` says when it is dragged.
pub fn carries_what(el: El, what: impl Fn(&App) -> Option<Carried> + 'static) -> El {
    let what = Rc::new(what);
    let out = Rc::clone(&what);
    el.on_drag_payload(move |app: &App| what(app).map(DragPayload::new))
        .drag_preview(App::carry_tile)
        .on_payload_drag_start(|app: &mut App, payload, _: &mut Tx| {
            if let Some(carried) = payload.downcast_ref::<Carried>() {
                let carry = Carry::picked_up(app, carried);
                let from = app.input.pointed;
                app.files.carry = Some(Carry { from, ..carry });
                app.files.away = None;
            }
        })
        .on_payload_drag_end(|app: &mut App, outcome, _: &mut Tx| {
            let carry = app.files.carry.take();
            // Known again when it comes back into the window.
            if outcome == PayloadDragOutcome::HandedOff {
                app.files.away = carry.map(|carry| Carry {
                    over: None,
                    ..carry
                });
            }
        })
        .drag_out(move |app: &App| {
            let carried = out(app)?;
            carried.is_real.then(|| of_system(&carried.paths))
        })
        .on_drag_end(|app: &mut App, _, _: &mut Tx| {
            app.files.carry = None;
            if let Some(away) = &mut app.files.away {
                away.ended = Some(Instant::now());
            }
        })
}

/// `paths` as the drag of the system has them, for other programs. Where that begins before they
/// have left the window, this window takes them back, with all that can be done to them here.
fn of_system(paths: &[PathBuf]) -> DragItem {
    let item = DragItem::new().allow_move();
    let item = if can::SWITCH_IN_DRAG {
        item.allow(DragOperation::Link).within_app()
    } else {
        item
    };
    paths.iter().fold(item, DragItem::file)
}

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Shows `paths` carried by the right button at `at`, over `folder`.
    pub(super) fn show_carry(&mut self, paths: &[PathBuf], at: [f32; 2], folder: PathBuf) {
        let mut carry = Carry::new(self, paths.into(), true);
        carry.right = Some(at);
        carry.over = Some(Over {
            way: carry.way(&folder, Mods::default()),
            target: Arc::new(Target::Folder(folder)),
        });
        self.files.carry = Some(carry);
    }

    /// What is carried now.
    #[cfg(test)]
    pub fn carried_now(&self) -> Option<Vec<PathBuf>> {
        Some(self.files.carry.as_ref()?.paths.to_vec())
    }
}

/// Whether anything will happen.
fn does(over: &Over) -> bool {
    over.target.folder().is_none() || over.way.is_some()
}

impl App {
    /// The drag of the right button on the list of `panel`.
    fn right_drag(&mut self, panel: Id, drag: &mut Drag, tx: &mut Tx) {
        let [x, y] = drag.window_point();
        match drag.phase {
            Phase::Down => {
                self.files.held = None;
                tx.elements_at(x, y, move |app: &mut Self, found, _| {
                    let item = found.iter().find_map(|it| item_with_key(it.key()?));
                    let tab = app.tab_of(panel);
                    let item = item.and_then(|id| tab?.path_of(id));
                    app.files.held = item.map(|item| Held {
                        panel,
                        item,
                        at: [x, y],
                    });
                });
            }
            Phase::Move => {
                if let Some(held) = &self.files.held
                    && (x - held.at[0]).hypot(y - held.at[1]) > SLACK
                {
                    let tab = self.tab_of(held.panel);
                    let item = tab.and_then(|tab| tab.listing.find([held.item.as_path()]).pop());
                    self.files.held = None;
                    if let Some(item) = item {
                        self.pick_up(panel, item);
                    }
                }
                let Some(carry) = &mut self.files.carry else {
                    return;
                };
                carry.right = Some([x, y]);
                let pick = Pick::new().drop_targets(true);
                tx.elements_at_with(x, y, pick, |app: &mut Self, found, tx| {
                    app.right_over(&found, tx);
                });
                tx.instant();
            }
            Phase::Up => {
                self.files.held = None;
                if drag.cancelled() {
                    self.files.carry = None;
                } else if self.files.carry.is_some() {
                    self.ask_way([x, y], tx);
                }
            }
        }
    }

    /// The right button carries the item `id`, or all that is chosen with it.
    fn pick_up(&mut self, panel: Id, id: u32) {
        self.input.down = None;
        if let Some(tab) = self.tab_of_mut(panel)
            && !tab.choice.marks.has(id)
        {
            tab.choice.only(id);
        }
        let carried = self.carried(panel, id);
        self.files.carry = carried.map(|it| Carry::picked_up(self, &it));
    }

    fn right_over(&mut self, found: &[Picked], tx: &mut Tx) {
        let Some(carry) = &self.files.carry else {
            return;
        };
        let target = found.iter().find_map(|it| {
            let target = it.data::<Arc<Target>>()?;
            takes(target, &carry.paths).then(|| Arc::clone(target))
        });
        match target {
            Some(target) => self.carry_over(&target, true, tx.mods(), tx),
            None => {
                if let Some(carry) = &mut self.files.carry {
                    carry.over = None;
                }
            }
        }
    }

    /// Asks what is done with what the right button let go.
    fn ask_way(&mut self, at: [f32; 2], tx: &mut Tx) {
        let Some(carry) = self.files.carry.take() else {
            return;
        };
        let Some(over) = carry.over else { return };
        let Some(folder) = over.target.folder().map(Path::to_path_buf) else {
            return self.land(&carry.paths, &over);
        };
        let mut lines = Lines::new();
        lines.head(&format!(
            "{} → {}",
            what(&carry.paths),
            self.name_of_path(&folder)
        ));
        let there = |path: &PathBuf| path.parent() == Some(folder.as_path());
        let all_there = carry.paths.iter().all(there);
        let is_trash = self.engines.around.bin.holds(&folder);
        for (way, icon) in [
            (Way::Move, &icons::ARROW_RIGHT),
            (Way::Copy, &icons::COPY),
            (Way::Link, &icons::LINK),
        ] {
            if way == Way::Move && all_there || way != Way::Move && is_trash {
                continue;
            }
            let (paths, folder) = (Arc::clone(&carry.paths), folder.clone());
            let item = Line::act(format!("{} Here", way.verb())).signed(icon);
            lines.line(item, move |app, _| {
                app.bring(paths.to_vec(), folder.clone(), way);
            });
        }
        lines.rule().line(Line::act("Cancel"), |_, _| {});
        self.open_menu(lines, Some(Hook::Point(at)), tx);
    }

    /// Files of the desktop's drag come over the window.
    fn carry_in(&mut self, tx: &Tx) {
        let Some(paths) = tx.drag_paths() else { return };
        let known = self.files.carry.as_ref();
        if known.is_none_or(|carry| *carry.paths != *paths) {
            let own = self.is_own(paths);
            self.files.carry = Some(Carry::new(self, paths.into(), own));
        }
    }

    /// Whether `paths` left this window to come back. Their drag may have just ended: when they are
    /// let go in this window, that is heard of before the drop.
    fn is_own(&self, paths: &[PathBuf]) -> bool {
        self.files.away.as_ref().is_some_and(|away| {
            *away.paths == *paths && away.ended.is_none_or(|ended| ended.elapsed() < LATE)
        })
    }

    /// What is carried is over `target`, or is not any longer.
    fn carry_over(&mut self, target: &Arc<Target>, on: bool, mods: Mods, tx: &mut Tx) {
        let Some(carry) = &mut self.files.carry else {
            return;
        };
        if !on {
            // It may be over the next one already.
            carry.over.take_if(|over| over.target == *target);
            return;
        }
        let way = target.folder().and_then(|folder| carry.way(folder, mods));
        let over = Over {
            target: Arc::clone(target),
            way,
        };
        if carry.over.as_ref().is_none_or(|now| now.target != *target) {
            carry.since = Instant::now();
            if matches!(**target, Target::Tab(..)) {
                tx.wake_after_key(SPRINGS, SPRING);
            }
        }
        carry.over = Some(over);
    }

    /// Shift and Control say anew what will be done with what is carried. False when nothing is.
    pub fn keys_held(&mut self, mods: Mods, tx: &mut Tx) -> bool {
        let Some(carry) = &mut self.files.carry else {
            return false;
        };
        // Alt+Tab may come next. The pointer need not leave this window for that, which may fill the
        // screen, and our own drag ends when another one comes to the front.
        if can::SWITCH_IN_DRAG && (mods.alt || mods.logo) && carry.goes_out && carry.right.is_none()
        {
            tx.handoff_drag_out(of_system(&carry.paths));
        }
        if let Some(mut over) = carry.over.take() {
            over.way = over.target.folder().and_then(|it| carry.way(it, mods));
            carry.over = Some(over);
        }
        true
    }

    /// Brings the tab to the front that files are held over. True when one came.
    pub fn poll_carry(&mut self, tx: &mut Tx) -> bool {
        let Some(carry) = &self.files.carry else {
            return false;
        };
        let Some(Target::Tab(id, _)) = carry.over.as_ref().map(|over| &*over.target) else {
            return false;
        };
        let id = *id;
        if carry.since.elapsed() < SPRING {
            return false;
        }
        let panel = self
            .panels
            .iter()
            .find(|panel| panel.tab().id != id && panel.tabs().iter().any(|tab| tab.id == id))
            .map(|panel| panel.id);
        let Some(panel) = panel else { return false };
        self.show_tab(panel, id, tx);
        true
    }

    /// The button came up over something that takes what is carried.
    fn let_go(&mut self, _: &mut Tx) {
        if let Some(carry) = self.files.carry.take()
            && let Some(over) = &carry.over
        {
            self.land(&carry.paths, over);
        }
    }

    fn land(&mut self, paths: &[PathBuf], over: &Over) {
        let paths = paths.to_vec();
        match &*over.target {
            Target::Folder(folder) | Target::Tab(_, folder) => {
                if let Some(way) = over.way {
                    self.bring(paths, folder.clone(), way);
                }
            }
            Target::Program(program) => self.ask_to_run(program.clone(), paths),
            Target::Tag(tag) => self.tag(paths, tag),
            Target::Bookmarks => self.bookmark(paths),
            Target::Shelf => self.put_on_shelf(paths),
        }
    }

    /// Asks whether `program` is started with `files`.
    fn ask_to_run(&mut self, program: PathBuf, files: Vec<PathBuf>) {
        let title = format!("Open {} with “{}”?", what(&files), name(&program));
        let about = "It runs as a program and can do all that you can do.";
        let ask = Ask::new(&icons::PLAY, title, about).about(files.clone());
        self.show(ask.answer("Run", move |app, _| {
            app.run_with(program.clone(), files.clone());
        }));
    }

    /// Starts `program` with `files`.
    pub fn run_with(&mut self, program: PathBuf, files: Vec<PathBuf>) {
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(
            self.engines
                .errand(move || launcher.run_program(&program, &files).err()),
        );
    }

    /// Bookmarks the folders among `paths`.
    pub fn bookmark(&mut self, paths: Vec<PathBuf>) {
        self.later(
            move || paths.into_iter().filter(|path| path.is_dir()).collect(),
            |app, folders, _| app.bookmark_folders(folders),
        );
    }

    fn bookmark_folders(&mut self, folders: Vec<PathBuf>) {
        if folders.is_empty() {
            return self.notices.say("Only folders can be bookmarks");
        }
        let marks = &mut self.saved.bookmarks;
        let new: Vec<PathBuf> = folders
            .into_iter()
            .filter(|folder| !marks.contains(folder))
            .collect();
        let said = match new.as_slice() {
            [] => "Bookmarked already".to_owned(),
            [one] => format!("Bookmarked “{}”", name(one)),
            many => format!("Bookmarked {} folders", many.len()),
        };
        marks.extend(new);
        self.keep_saved();
        self.notices.say(said);
    }

    /// What letting go now would do.
    fn carry_does(&self) -> Option<String> {
        let over = self.files.carry.as_ref()?.over.as_ref()?;
        Some(match &*over.target {
            Target::Folder(folder) | Target::Tab(_, folder) => {
                let (way, to) = (over.way?, self.name_of_path(folder));
                match way {
                    Way::Link => format!("Link in {to}"),
                    _ => format!("{} to {to}", way.verb()),
                }
            }
            Target::Program(program) => format!("Open with {}", name(program)),
            Target::Tag(tag) => format!("Tag “{tag}”"),
            Target::Bookmarks => "Bookmark".into(),
            Target::Shelf => "Keep on the shelf".into(),
        })
    }

    /// What is carried, as it is drawn at the pointer.
    fn carry_tile(&self) -> El {
        let Some(carry) = &self.files.carry else {
            return rune::el();
        };
        let look = &self.look;
        let c = &look.colors;
        let first = carry.paths.first().map(PathBuf::as_path);
        let sign = first.map(|path| match carry.paths.len() {
            1 => sign(look, path, carry.is_folder, 16.0),
            _ => rune::icon(&icons::COPY, 16.0).color(c.quiet),
        });
        rune::col()
            .max_w(280.0)
            .px(10.0)
            .py(6.0)
            .gap(1.0)
            .radius(look.corner(style::CONTROL + 2.0))
            .fill(c.raised)
            .border(1.0, c.line)
            .shadow(4.0, 14.0, c.shadow)
            .child(
                rune::row().gap(8.0).items_center().children(sign).child(
                    line(what(&carry.paths), style::LABEL, c.ink)
                        .truncate_middle()
                        .shrink()
                        .min_w(0.0),
                ),
            )
            .children(self.carry_does().map(|does| {
                line(does, style::META, c.accent_text)
                    .truncate()
                    .shrink()
                    .min_w(0.0)
            }))
    }
}

/// What the right button carries, at the pointer.
pub fn right_tile(app: &App) -> Option<El> {
    let [x, y] = app.files.carry.as_ref()?.right?;
    Some(
        rune::el()
            .key("carried")
            .pin(Some(x + BESIDE[0]), Some(y + BESIDE[1]), None, None)
            .inert()
            .a11y_hidden()
            .child(app.carry_tile()),
    )
}
