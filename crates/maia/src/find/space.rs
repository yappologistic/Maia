//! Space Used: what is in a folder by size, as a ring with a list or as blocks, and what of the
//! whole disk could go.

mod chart;
mod free;
mod list;
mod map;
mod ring;

use std::path::PathBuf;

use maia_base::bin;
use maia_base::say;
use maia_base::words::THE_BIN;
use maia_find::free_up::{FreeUp, Places};
use maia_find::space::{Books, Key as Piece, Space};
use maia_ops::Task;
use maia_ui::{Button, IconButton, Kind, Look, Segments, hairline, icons, line, style};
use rune::{El, Icon, Key, KeyEvent, Tx, WakeKey};

use super::ask::{self, Ask, Return};
use super::rows::{self, status, step};
use crate::app::App;
use crate::dialog::News;
use crate::files::what;
use crate::finder::How;
use crate::keys;
use crate::page::Page;
use crate::panel::Panel;
use crate::panels::Id;

const LIST: &str = "space/list";
/// Wakes the page to put the list in order after sizes came in.
const ORDER: WakeKey = WakeKey::new(103);
const HEADER: f32 = style::TOOLS;
const FOOT: f32 = 50.0;
/// The same while it asks and is too narrow for the question beside its buttons.
const ASKS: f32 = 112.0;
/// Narrower than this the foot has room for one button.
const NARROW: f32 = 460.0;

/// What is shown of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    Contents,
    Map,
    FreeUp,
}

const ALL: [Shown; 3] = [Shown::Contents, Shown::Map, Shown::FreeUp];

pub(super) struct SpaceUsed {
    space: Space,
    free: Option<FreeUp>,
    shown: Shown,
    /// The part of the ring under the pointer.
    pointed: Option<Piece>,
    /// The bar of the chart under the pointer.
    day: Option<usize>,
    ask: Option<Ask>,
    /// Bytes the question to free room is about.
    asked: u64,
    /// The job that frees room.
    freeing: Option<u64>,
}

/// The two records that are kept of sizes, where a person who goes back to 0.7 has them too.
pub(super) fn books(app: &App) -> Books {
    let data = &app.engines.around.data;
    Books {
        growth: data.join("space-readings"),
        disks: data.join("space-history"),
    }
}

pub(super) fn open(app: &mut App, folder: PathBuf) {
    let space = Space::start(folder, books(app), app.engines.bell.wake());
    let shown = if app.find.space_as_map {
        Shown::Map
    } else {
        Shown::Contents
    };
    app.open_page(SpaceUsed::new(space, shown));
}

pub(super) fn open_free_up(app: &mut App) {
    let folder = app.tab().path.clone();
    let space = Space::start_on_disk(folder, books(app), app.engines.bell.wake());
    app.open_page(SpaceUsed::new(space, Shown::FreeUp));
}

/// Lends the page of the panel `id` to `with`.
fn on(
    id: Id,
    with: impl Fn(&mut SpaceUsed, &mut App, &mut Tx) -> News + 'static,
) -> impl Fn(&mut App, &mut Tx) + 'static {
    move |app: &mut App, tx: &mut Tx| {
        app.panels.focus(id);
        app.in_page::<SpaceUsed>(id, |page, app| with(page, app, tx));
    }
}

impl SpaceUsed {
    fn new(space: Space, shown: Shown) -> Self {
        Self {
            space,
            free: None,
            shown,
            pointed: None,
            day: None,
            ask: None,
            asked: 0,
            freeing: None,
        }
    }

    fn show(&mut self, app: &mut App, shown: Shown) -> News {
        self.shown = shown;
        if shown != Shown::FreeUp {
            app.find.space_as_map = shown == Shown::Map;
        }
        (self.pointed, self.day, self.ask) = (None, None, None);
        News::Some
    }

    /// Looks for what can go, once it is known on which disk.
    fn start_free(&mut self, app: &App) {
        let around = &app.engines.around;
        let (home, cache, bin) = (
            around.folders.home.clone(),
            around.cache.clone(),
            around.bin.clone(),
        );
        let places = move || Places::of(home, &cache, bin.folders());
        let root = maia_find::disks::top(self.space.folder());
        let wake = app.engines.bell.wake();
        self.free = Some(FreeUp::start(root, places, books(app).disks, wake));
    }

    fn enter(&mut self, row: usize) -> News {
        self.pointed = None;
        self.ask = None;
        if !self.space.enter(row) {
            self.space.select(row);
        }
        News::Some
    }

    fn up(&mut self, app: &mut App) -> News {
        self.pointed = None;
        self.ask = None;
        if !self.space.up() {
            let root = app.short(self.space.root());
            let words = format!("Space used was opened in {root}: it goes no higher");
            app.notices.say(words);
        }
        News::Some
    }

    fn toggle(&mut self, row: usize) -> News {
        self.space.select(row);
        self.space.toggle(row);
        self.ask = None;
        News::Some
    }

    /// Asks before the checked items go to the trash, or before what is chosen is freed.
    fn ask(&mut self, id: Id, tx: &mut Tx) -> News {
        let news = self.ask_at(tx.clock());
        if let Some(ask) = &self.ask {
            ask.comes_up(&page_key(id), tx);
        }
        news
    }

    fn ask_at(&mut self, now: f64) -> News {
        if self.shown == Shown::FreeUp {
            let Some(free) = self.free.as_ref().filter(|free| free.is_ready()) else {
                return News::None;
            };
            self.asked = free.chosen();
            let question = free.question();
            let (words, about) = question.split_once("? ").unwrap_or((&question, ""));
            self.ask = Some(Ask {
                words: format!("{}?", words.trim_end_matches('?')),
                about: about.to_owned(),
                yes: "Delete",
                for_good: true,
                is_red: false,
                since: now,
            });
            return News::Some;
        }
        let (count, size) = self.space.checked();
        if count == 0 {
            return News::None;
        }
        // What is not added up yet can't be said, but it can be said that there is more.
        let known = (0..self.space.count())
            .filter_map(|row| self.space.row(row))
            .filter(|item| self.space.is_checked(item))
            .all(|item| item.size.is_some());
        let least = if known { "" } else { "more than " };
        let items = say::count(count, "item", "items");
        self.ask = Some(Ask {
            words: format!("Move {items} ({least}{}) to {THE_BIN}?", say::size(size)),
            about: "Undo brings it back.".into(),
            yes: concat!("Move to ", bin!()),
            for_good: false,
            is_red: false,
            since: now,
        });
        News::Some
    }

    /// The person said yes.
    fn go(&mut self, app: &mut App) -> News {
        if self.ask.take().is_none() {
            return News::None;
        }
        if self.shown == Shown::FreeUp {
            if let Some(free) = &mut self.free {
                free.go();
            }
            return News::Some;
        }
        let paths = self.space.take_checked();
        if !paths.is_empty() {
            let what = what(&paths);
            let done = format!("Moved {what} to {THE_BIN}");
            app.start(Task::Trash(paths), Some(done));
        }
        News::Some
    }

    /// Shows what the keyboard is at in the list of its folder.
    fn show_in_list(&self, app: &mut App) -> News {
        let Some(item) = self.space.current() else {
            return app.show_found(self.space.folder().to_path_buf(), true, How::Here);
        };
        app.show_found(self.space.path(item), false, How::Here)
    }

    /// Takes in what can go, and deletes what was looked at once more.
    fn poll_free(&mut self, app: &mut App) -> bool {
        if self.free.is_none() {
            // The folder of a whole disk is only known once it was read.
            if self.shown == Shown::FreeUp && !self.space.is_reading() {
                self.start_free(app);
                return true;
            }
            return false;
        }
        if let Some(job) = self.freeing
            && !app.jobs.running.iter().any(|running| running.job.id == job)
        {
            self.freeing = None;
            self.space.look_at_disk();
            if let Some(free) = &mut self.free {
                free.is_freed();
            }
            return true;
        }
        let Some(free) = &mut self.free else {
            return false;
        };
        let changed = free.poll();
        if self.shown == Shown::FreeUp && self.ask.is_some() && free.chosen() != self.asked {
            // More was found that is chosen from the start: nobody said yes to that.
            self.ask = None;
        }
        let Some(going) = free.going() else {
            return changed;
        };
        if going.changed > 0 {
            let left = say::count(going.changed, "folder", "folders");
            app.notices.complain(format!(
                "Left {left} alone: not the same as when they were found"
            ));
        }
        if going.things.is_empty() {
            free.is_freed();
            return true;
        }
        let done = format!("Freed {}", say::size(going.size));
        app.start(Task::Delete(going.things), Some(done));
        self.freeing = app.jobs.running.last().map(|running| running.job.id);
        true
    }

    fn header(&self, app: &App, id: Id, wide: f32) -> El {
        let look = &app.look;
        let can_go_up = self.shown != Shown::FreeUp && self.space.folder() != self.space.root();
        let up = can_go_up.then(|| {
            IconButton::new(look, format!("{id}/space-up"), &icons::ARROW_UP, "Up")
                .keys(vec!["Backspace".into()])
                .on_press(on(id, |page, app, _| page.up(app)))
                .el()
        });
        let close = IconButton::new(look, format!("{id}/space-close"), &icons::X, "Close")
            .keys(vec!["Esc".into()])
            .on_press(on(id, |_, _, _| News::Close))
            .el();
        rune::row()
            .w_full()
            .h(HEADER)
            .pl(if can_go_up { 10.0 } else { 18.0 })
            .pr(10.0)
            .gap(8.0)
            .items_center()
            .children(up)
            // Without room for it: the path above says where this is.
            .child(if wide < 300.0 {
                rune::spacer()
            } else {
                self.heading(app)
            })
            .child(self.tabs(look, id, wide))
            .child(close)
    }

    /// What folder or disk this is about, and how full the disk is.
    fn heading(&self, app: &App) -> El {
        let c = &app.look.colors;
        let folder = match self.free.as_ref().filter(|_| self.shown == Shown::FreeUp) {
            Some(free) => format!("Disk at {}", app.short(free.root())),
            None => app.place_words(self.space.folder(), "Home"),
        };
        let disk = self.space.disk().map(|(total, free)| {
            if self.shown == Shown::FreeUp {
                format!("{} free of {}", say::size(free), say::size(total))
            } else {
                format!("{} free", say::size(free))
            }
        });
        let about: Vec<String> = disk.into_iter().chain(self.grown()).collect();
        let about = (!about.is_empty()).then(|| about.join(" · "));
        let folder = line(folder, style::LABEL, c.ink).truncate_middle();
        rune::col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .child(folder.role("heading"))
            .children(about.map(|about| line(about, style::META, c.quiet).truncate()))
    }

    fn tabs(&self, look: &Look, id: Id, wide: f32) -> El {
        let names = if wide < 420.0 {
            ["List", "Map", "Free"]
        } else {
            ["Contents", "Map", "Free Up"]
        };
        let at = ALL.iter().position(|shown| *shown == self.shown);
        let key = format!("{id}/space-tabs");
        Segments::new(look, key, "What to show", names, at.unwrap_or(0)).el(
            move |app: &mut App, at, tx: &mut Tx| {
                on(id, move |page: &mut SpaceUsed, app, _| {
                    page.show(app, ALL.get(at).copied().unwrap_or(Shown::Contents))
                })(app, tx);
            },
        )
    }

    fn foot_high(&self, wide: f32) -> f32 {
        match &self.ask {
            // The question takes two lines there.
            Some(_) if wide < 300.0 => ASKS + 20.0,
            Some(_) if wide < NARROW => ASKS,
            _ => FOOT,
        }
    }

    fn foot(&self, app: &App, id: Id, wide: f32) -> El {
        let look = &app.look;
        let parts = if let Some(ask) = &self.ask {
            ask::foot(
                look,
                &page_key(id),
                ask,
                wide < NARROW,
                // The keyboard goes back to the page.
                on(id, move |page, app, tx| {
                    tx.focus_in(page_key(id), LIST, false);
                    page.go(app)
                }),
                on(id, move |page, _, tx| {
                    tx.focus_in(page_key(id), LIST, false);
                    page.ask = None;
                    News::Some
                }),
            )
        } else if self.shown == Shown::FreeUp {
            self.free_foot(app, id)
        } else {
            let (count, _) = self.space.checked();
            let show = (wide >= NARROW).then(|| {
                Button::new(look, format!("{id}/space-show"), "Show in Folder")
                    .off(self.space.count() == 0)
                    .on_press(on(id, |page, app, _| page.show_in_list(app)))
                    .el()
            });
            let trash = Button::new(
                look,
                format!("{id}/space-trash"),
                concat!("Move to ", bin!()),
            )
            .kind(Kind::Main)
            .off(count == 0)
            .on_press(on(id, move |page, _, tx| page.ask(id, tx)))
            .el();
            let mut parts = vec![status(look, self.told())];
            // What goes on is first in the manner of Windows.
            if look.is_windows() {
                parts.push(trash);
                parts.extend(show);
            } else {
                parts.extend(show);
                parts.push(trash);
            }
            parts
        };
        rune::col().w_full().child(hairline(look)).child(
            rune::row()
                .w_full()
                .h(self.foot_high(wide) - 1.0)
                .pl(18.0)
                .pr(12.0)
                .gap(8.0)
                .items_center()
                .children(parts),
        )
    }

    /// How much the folder changed since the earlier count, once all of it is counted.
    fn grown(&self) -> Option<String> {
        let before = self.space.before()?;
        if self.shown == Shown::FreeUp || self.space.is_counting() {
            return None;
        }
        let (now, then) = (self.space.total(), before.total());
        let change = i64::try_from(i128::from(now) - i128::from(then)).ok()?;
        let change = maia_find::growth::change(change);
        Some(format!("{change} since {}", before.label()))
    }

    fn told(&self) -> String {
        if self.space.is_reading() {
            return "Reading the folder…".into();
        }
        let count = self.space.count();
        if count == 0 {
            return "This folder is empty".into();
        }
        let (checked, size) = self.space.checked();
        if checked > 0 {
            let checked = say::number(checked as u64);
            return format!("{checked} checked, {}", say::size(size));
        }
        let waiting = (0..count)
            .filter_map(|row| self.space.row(row))
            .filter(|item| item.size.is_none())
            .count();
        if waiting > 0 {
            return format!("Counting {}…", say::count(waiting, "folder", "folders"));
        }
        let items = say::count(count, "item", "items");
        format!("{items}, {}", say::size(self.space.total()))
    }

    fn key_contents(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let mut at = self.space.cursor();
        if step(&mut at, self.space.count(), event, true) {
            self.space.select(at);
            rows::reveal(tx, LIST, at);
            return News::Some;
        }
        if rows::is_space(event, tx) {
            return self.toggle(at);
        }
        if rows::is_return(event, tx) {
            return match &self.ask {
                Some(ask) => match ask.on_return(tx) {
                    Return::Unread => News::Some,
                    Return::Yes => self.go(app),
                    Return::No => ask::close(&mut self.ask),
                },
                None => self.enter(at),
            };
        }
        match &event.key {
            Key::Backspace => self.up(app),
            Key::Delete => self.ask(app.panels.active(), tx),
            Key::Text(letter) if letter.eq_ignore_ascii_case("s") && plain(event) => {
                self.sort(!self.space.is_by_change())
            }
            _ => News::None,
        }
    }

    fn sort(&mut self, by_change: bool) -> News {
        if self.space.before().is_none() {
            return News::None;
        }
        self.space.sort_by_change(by_change);
        News::Some
    }
}

#[cfg(any(test, feature = "pictures"))]
impl SpaceUsed {
    /// Shows a part of it and waits until all in it is counted.
    pub(super) fn ready(app: &mut App, shown: Shown) {
        let id = app.panels.active();
        app.in_page::<Self>(id, |page, app| {
            page.show(app, shown);
            super::scenes::until(|| {
                app.engines.totals.poll();
                let adds = shown != Shown::FreeUp;
                page.space.poll(adds.then_some(&mut app.engines.totals));
                page.poll_free(app);
                match &page.free {
                    Some(free) => !free.is_looking(),
                    None => adds && page.space.count() > 0 && !page.space.is_counting(),
                }
            });
            News::Some
        });
    }

    /// Checks the two biggest, or takes what is chosen from the start, and asks.
    pub(super) fn asked(app: &mut App) {
        let id = app.panels.active();
        app.in_page::<Self>(id, |page, _| {
            if page.shown != Shown::FreeUp {
                page.toggle(0);
                page.toggle(1);
            }
            page.ask_at(0.0)
        });
    }
}

/// The key of the page in the panel `id`, which those of its buttons begin with.
fn page_key(id: Id) -> String {
    format!("{id}/space")
}

fn plain(event: &KeyEvent) -> bool {
    keys::plain(event.mods) && !event.mods.logo
}

impl Page for SpaceUsed {
    fn title(&self) -> String {
        match self.shown {
            Shown::FreeUp => "Free up space".into(),
            _ => "Space used".into(),
        }
    }

    fn icon(&self) -> &'static Icon {
        &icons::CHART_PIE
    }

    fn asks(&self) -> bool {
        self.ask.is_some()
    }

    fn view(&self, app: &App, panel: &Panel, room: [f32; 2]) -> El {
        let id = panel.id;
        let inside = [
            room[0],
            (room[1] - HEADER - self.foot_high(room[0]) - 1.0).max(0.0),
        ];
        let body = match self.shown {
            Shown::Contents => self.contents(app, id, inside),
            Shown::Map => self.blocks(app, id, inside),
            Shown::FreeUp => self.free_view(app, id, inside),
        };
        rune::col()
            .key(page_key(id))
            .size(room[0], room[1])
            .child(self.header(app, id, room[0]))
            .child(hairline(&app.look))
            .child(body.w_full().h(inside[1]))
            .child(self.foot(app, id, room[0]))
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if tx.text_focused() {
            return News::None;
        }
        if event.key == Key::Escape && self.ask.take().is_some() {
            tx.focus_in(page_key(app.panels.active()), LIST, false);
            return News::Some;
        }
        // While something is asked, Tab goes from one answer to the other.
        if event.key == Key::Tab && !event.mods.cmd && self.ask.is_none() {
            let at = ALL.iter().position(|shown| *shown == self.shown);
            let step = if event.mods.shift { 2 } else { 1 };
            let next = ALL.get((at.unwrap_or(0) + step) % 3);
            return self.show(app, next.copied().unwrap_or(Shown::Contents));
        }
        match self.shown {
            Shown::Contents | Shown::Map => self.key_contents(app, event, tx),
            Shown::FreeUp => self.key_free(app, event, tx),
        }
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        // While only what can go is shown, nothing has to be added up.
        let adds = self.shown != Shown::FreeUp;
        let mut changed = self.space.poll(adds.then_some(&mut app.engines.totals));
        if let Some(due) = self.space.due() {
            tx.wake_after_key(ORDER, due);
        }
        changed |= self.poll_free(app);
        if !changed {
            return News::None;
        }
        tx.instant();
        News::Some
    }
}
