//! The pictures of a folder by the day they were taken, a month at a time.

mod draw;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use maia_config::Command;
use maia_fs::kind::Kind;
use maia_fs::marks::Marks;
use maia_media::calendar::{Calendar, Date, Shot};
use maia_ui::icons;
use rune::{El, Icon, Key, KeyEvent, Tx};

use crate::app::App;
use crate::dialog::News;
use crate::inspect::time_of;
use crate::keys;
use crate::page::Page;
use crate::panel::Panel;
use crate::panels::Id;
use crate::tab::Glance;

/// The side of a picture in the strip below the days, in points.
const STRIP: f32 = 72.0;
/// Pictures of the strip that are asked for beyond what a month can show.
const MOST_STRIP: usize = 60;

/// The calendar of a tab.
pub struct Days {
    calendar: Calendar,
    /// The pictures of the days that are picked, by their places among all.
    picked: Arc<[u32]>,
    /// Counts the times that others were picked.
    picks: usize,
    /// How large a day is drawn, in points.
    cell: f32,
    /// The part of the strip that is in sight.
    strip: std::ops::Range<usize>,
}

/// Opens the calendar of the pictures in the tab in front, or closes it.
pub fn open(app: &mut App) {
    if app.page_as::<Days>().is_some() {
        app.close_page();
        return;
    }
    let shots = shots(app);
    if shots.is_empty() || !app.tab().is_real() {
        app.notices.say("No pictures here");
        return;
    }
    begin(app, shots);
}

/// The pictures in the list in front.
fn shots(app: &App) -> Vec<Shot> {
    let tab = app.tab();
    let shots = tab.view.items.iter().filter_map(|id| {
        let item = tab.item(*id)?;
        let fits = item.kind() == Kind::Picture && !item.is_folder() && item.special().is_none();
        Some(Shot {
            path: tab.path_of(*id).filter(|_| fits)?.into(),
            modified: time_of(item.modified()),
        })
    });
    shots.collect()
}

fn begin(app: &mut App, shots: Vec<Shot>) {
    let facts = Arc::clone(&app.engines.knowledge.insides);
    let calendar = Calendar::new(shots, facts, app.engines.bell.wake());
    app.open_page(Days {
        calendar,
        picked: Arc::new([]),
        picks: 0,
        cell: 96.0,
        strip: 0..12,
    });
}

/// Lends the calendar in the panel `id` to `with`.
fn on(
    id: Id,
    with: impl Fn(&mut Days, &mut App, &mut Tx) -> News + 'static,
) -> impl Fn(&mut App, &mut Tx) + 'static {
    move |app: &mut App, tx: &mut Tx| {
        app.panels.focus(id);
        app.in_page::<Days>(id, |page, app| with(page, app, tx));
    }
}

impl Days {
    /// Picks a day, or all from where the run began, and chooses its pictures in the list.
    fn pick(&mut self, app: &mut App, date: Date, run: bool) -> News {
        self.calendar.pick(date, run);
        self.follow(app)
    }

    /// The list has the pictures of the days that are picked chosen.
    fn follow(&mut self, app: &mut App) -> News {
        self.picked = self.calendar.picked().into();
        self.picks += 1;
        self.strip = 0..12;
        let shots = self.calendar.shots();
        let paths = self.picked.iter();
        let paths: Vec<&Path> = paths
            .filter_map(|place| shots.get(*place as usize).map(|shot| &*shot.path))
            .collect();
        let tab = app.tab_mut();
        // The list may have changed meanwhile: only what is still in it.
        let mut ids = tab.listing.find(paths);
        ids.retain(|id| tab.view.has(*id));
        let first = ids.first().copied();
        tab.choice.choose(Marks::new());
        tab.choice.put_back(ids, first);
        tab.glance = Some(Glance::Cursor);
        News::Some
    }

    /// Shows the picture at `path` large, and the others after it.
    fn view(app: &mut App, path: Option<PathBuf>, tx: &mut Tx) -> News {
        let Some(path) = path else { return News::None };
        let tab = app.tab_mut();
        let found = tab.listing.find([path.as_path()]).first().copied();
        let Some(id) = found.filter(|id| tab.view.has(*id)) else {
            return News::Some;
        };
        tab.choice.cursor = Some(id);
        tab.glance = Some(Glance::Cursor);
        app.run(Command::ViewPictures, tx);
        News::Some
    }

    /// The first picture of what is picked.
    fn first(&self) -> Option<PathBuf> {
        Some(self.calendar.first()?.path.to_path_buf())
    }

    /// The picture at `place` of what is picked.
    fn shot(&self, place: usize) -> Option<&Shot> {
        let shot = *self.picked.get(place)?;
        self.calendar.shots().get(shot as usize)
    }

    /// Asks for the small pictures of the days of the month and of the strip.
    fn ask(&self, app: &mut App) {
        let mut wanted: Vec<(Arc<Path>, Option<SystemTime>)> = Vec::new();
        let mut add = |shot: Option<&Shot>| {
            if let Some(shot) = shot {
                wanted.push((Arc::clone(&shot.path), shot.modified));
            }
        };
        if let Some(month) = self.calendar.month() {
            for day in 0..i64::from(month.days()) {
                let shots = self.calendar.on(month.first().moved(day));
                let first = shots.first().map(|place| *place as usize);
                add(first.and_then(|place| self.calendar.shots().get(place)));
            }
        }
        let strip = self.strip.clone().take(MOST_STRIP);
        strip.for_each(|place| add(self.shot(place)));
        app.want_covers(wanted, self.cell);
    }
}

impl Page for Days {
    fn title(&self) -> String {
        "Calendar".into()
    }

    fn icon(&self) -> &'static Icon {
        &icons::CALENDAR_DAYS
    }

    fn shows_choice(&self) -> bool {
        true
    }

    fn view(&self, app: &App, panel: &Panel, room: [f32; 2]) -> El {
        self.draw(app, panel.id, room)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let mods = event.mods;
        if !keys::plain(mods) || mods.logo || tx.text_focused() {
            return News::None;
        }
        let days = match event.key {
            Key::Left => -1,
            Key::Right => 1,
            Key::Up => -7,
            Key::Down => 7,
            Key::PageUp | Key::PageDown => {
                let on = event.key == Key::PageDown;
                self.calendar.turn(if on { 1 } else { -1 });
                return News::Some;
            }
            Key::Enter => return Self::view(app, self.first(), tx),
            _ => return News::None,
        };
        self.calendar.step(days, mods.shift);
        self.follow(app)
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let changed = self.calendar.poll();
        self.ask(app);
        if !changed {
            return News::None;
        }
        tx.instant();
        News::Some
    }
}

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Opens the calendar as if the pictures had been taken in the weeks before the last.
    pub fn calendar_of_weeks(&mut self) {
        let mut shots = shots(self);
        let last = maia_base::time::from_local(2025, 8, 24, 12, 0, 0).unwrap_or_default();
        for (n, shot) in (0_i64..).zip(&mut shots) {
            let day = 60 * 60 * 24;
            shot.modified = Some(maia_base::time::from_seconds(
                last - n / 3 * day * 3 - n % 2 * day,
            ));
        }
        begin(self, shots);
    }

    /// Waits until the calendar in front knows its dates, and picks the day of its last picture.
    pub fn calendar_ready(&mut self, picks: bool) {
        let id = self.panels.active();
        self.in_page::<Days>(id, |page, app| {
            while page.calendar.is_reading() {
                page.calendar.poll();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            if let Some(day) = page.calendar.cursor().filter(|_| picks) {
                page.pick(app, day, false);
            }
            page.ask(app);
            News::Some
        });
    }
}
