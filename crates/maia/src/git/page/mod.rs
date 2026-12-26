//! The page of a repository: its history, and what is not committed yet. Both are parts of one
//! page, and each is made when it is first looked at.

mod commands;
mod header;

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_git::Repository;
use maia_git::act::Finished;
use maia_git::status::Status;
use maia_ui::{hairline, icons, style};
use rune::{El, Icon, Key, KeyEvent, TextEdit, Tx, WakeKey};

use super::changes::Changes;
use super::history::{Asked, History};
use super::reader::{self, Around, BAR, Place, Reader};
use crate::app::App;
use crate::dialog::News;
use crate::page::{Page, within};
use crate::panel::Panel;
use crate::panels::Id;
use crate::popup::Hook;

/// From this width on, a commit or a change is beside the list rather than in place of it.
const WIDE: f32 = 820.0;

/// Wakes for a search once typing pauses.
const SEARCH: WakeKey = WakeKey::new(110);

/// The two parts of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    History,
    Changes,
}

/// A field of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Search,
    Summary,
    Body,
}

/// The page.
pub struct GitPage {
    repository: Repository,
    /// The folder it was opened from, below the top of the work tree.
    within: PathBuf,
    part: Part,
    history: Option<History>,
    changes: Option<Changes>,
    /// Where the page was last drawn, and whether it is wide there.
    place: Cell<(Id, bool)>,
    /// What was last known of the work tree, to tell when it is news.
    status: Option<Arc<Status>>,
}

impl GitPage {
    /// The page of `status`'s work tree, opened from a tab at `folder` in the panel `id`.
    fn new(app: &App, status: &Arc<Status>, folder: &std::path::Path, id: Id) -> Self {
        let repository = status.repository().clone();
        let within = repository.relative(folder).map(PathBuf::from);
        let is_wide = app.panels.get(id).is_some_and(|it| it.room[0] >= WIDE);
        Self {
            within: within.unwrap_or_default(),
            repository,
            part: Part::History,
            history: None,
            changes: None,
            place: Cell::new((id, is_wide)),
            status: Some(Arc::clone(status)),
        }
    }

    /// Turns to a part, which is made if it was not there yet.
    fn turn_to(&mut self, app: &App, part: Part) {
        self.part = part;
        match part {
            Part::History => drop(self.history(app)),
            Part::Changes => drop(self.changes(app)),
        }
    }

    fn history(&mut self, app: &App) -> &mut History {
        self.history.get_or_insert_with(|| {
            let cache = app.engines.around.cache.join("maia/history");
            let wake = app.engines.bell.wake();
            let is_side = app.settings.diff_side;
            History::new(&self.repository, Some(cache), &wake, is_side)
        })
    }

    fn changes(&mut self, app: &App) -> &mut Changes {
        self.changes.get_or_insert_with(|| {
            let draft = app.git.draft(self.repository.root());
            let wake = app.engines.bell.wake();
            Changes::new(&self.repository, wake, draft, app.settings.diff_side)
        })
    }

    /// Takes in what is new, without what needs the window. Also gives back how soon to ask
    /// again.
    fn take_in(&mut self, app: &mut App) -> (bool, Option<Duration>) {
        let (id, is_wide) = self.place.get();
        let status = app.tab_of(id).and_then(|tab| tab.status().cloned());
        let is_same = match (&self.status, &status) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        let mut news = !is_same;
        if !is_same {
            self.status = status;
            if let Some(changes) = &mut self.changes {
                changes.reread();
            }
            if let Some(history) = &mut self.history {
                history.look();
            }
        }
        let many = self.status.as_ref().map_or(0, |status| status.changes());
        let is_side = app.settings.diff_side;
        let mut again = None;
        if let Some(changes) = &mut self.changes {
            changes.turn(is_side);
            news |= changes.poll();
            if changes.is_done() {
                self.turn_to(app, Part::History);
            }
        }
        if let Some(history) = &mut self.history {
            history.turn(is_side);
            let (is_new, soon) = history.poll(many, Instant::now());
            news |= is_new;
            again = soon;
            if is_wide {
                news |= history.follow();
            }
        }
        (news, again)
    }

    /// A change of a repository has ended.
    pub fn finished(&mut self, finished: &Finished) {
        if finished.repository.root() != self.repository.root() {
            return;
        }
        if let Some(changes) = &mut self.changes {
            changes.finished(finished);
        }
        if let Some(history) = &mut self.history {
            history.look();
        }
    }

    /// Reads everything anew.
    pub fn refresh(&mut self) {
        if let Some(history) = &mut self.history {
            history.reload();
        }
        if let Some(changes) = &mut self.changes {
            changes.reread();
        }
    }

    /// Goes back by one step. False when the page is all there is to leave.
    fn step_back(&mut self) -> bool {
        match self.part {
            Part::History => self.history.as_mut().is_some_and(History::step_back),
            Part::Changes => {
                if self.changes.as_mut().is_some_and(Changes::step_back) {
                    return true;
                }
                // The history is where one came from, if it was there.
                let was_there = self.history.is_some();
                if was_there {
                    self.part = Part::History;
                }
                was_there
            }
        }
    }

    fn history_view(&self, app: &App, id: Id, room: [f32; 2], has_keys: bool) -> El {
        let look = &app.look;
        let Some(history) = &self.history else {
            return rune::el();
        };
        let is_wide = room[0] >= WIDE;
        let reader = |width: f32| {
            let reader = history.reader.as_ref()?;
            let place = Place {
                id,
                room: [width, (room[1] - BAR - 1.0).max(0.0)],
                has_keys: has_keys && history.is_inside,
            };
            let around = Around {
                has_back: !is_wide || history.came_from_comparison(),
                ways: history.ways(),
            };
            Some(
                rune::col()
                    .size(width, room[1])
                    .child(reader.bar(app, id, around, width))
                    .child(hairline(look))
                    .child(reader::view(app, reader, place)),
            )
        };
        if history.reader.as_ref().is_some_and(Reader::is_large) {
            return reader(room[0]).unwrap_or_else(rune::el);
        }
        if !is_wide {
            let shown = reader(room[0]).filter(|_| history.is_inside);
            return shown
                .unwrap_or_else(|| history.list(app, id, room, has_keys && !history.is_inside));
        }
        let left = (room[0] * 0.42).clamp(340.0, 560.0).round();
        let list = history.list(app, id, [left, room[1]], has_keys && !history.is_inside);
        beside(look, room, list, reader(room[0] - left - 1.0))
    }

    fn changes_view(&self, app: &App, id: Id, room: [f32; 2], has_keys: bool) -> El {
        let Some(changes) = &self.changes else {
            return rune::el();
        };
        if changes.has_nothing() {
            return changes.side(app, id, room, has_keys);
        }
        if room[0] < WIDE {
            return if changes.is_inside {
                changes.change(app, id, room, true)
            } else {
                changes.side(app, id, room, has_keys)
            };
        }
        let left = (room[0] * 0.36).clamp(320.0, 420.0).round();
        let side = changes.side(app, id, [left, room[1]], has_keys && !changes.is_inside);
        let change = changes.change(app, id, [room[0] - left - 1.0, room[1]], false);
        beside(&app.look, room, side, Some(change))
    }
}

/// Two regions with a line between them.
fn beside(look: &maia_ui::Look, room: [f32; 2], left: El, right: Option<El>) -> El {
    rune::row()
        .size(room[0], room[1])
        .child(left)
        .child(rune::el().w(1.0).h_full().fill(look.colors.line))
        .children(right)
}

impl Page for GitPage {
    fn title(&self) -> String {
        let root = self.repository.root();
        let name = root.file_name().unwrap_or(root.as_os_str());
        let what = match self.part {
            Part::History => "History",
            Part::Changes => "Changes",
        };
        format!("{} \u{b7} {what}", name.to_string_lossy())
    }

    fn icon(&self) -> &'static Icon {
        match self.part {
            Part::History => &icons::HISTORY,
            Part::Changes => &icons::GIT_COMMIT_HORIZONTAL,
        }
    }

    fn view(&self, app: &App, panel: &Panel, room: [f32; 2]) -> El {
        let id = panel.id;
        self.place.set((id, room[0] >= WIDE));
        let has_keys = app.panels.active() == id;
        let below = [room[0], (room[1] - style::TOOLS - 1.0).max(0.0)];
        let part = match self.part {
            Part::History => self.history_view(app, id, below, has_keys),
            Part::Changes => self.changes_view(app, id, below, has_keys),
        };
        rune::col()
            .size(room[0], room[1])
            .child(self.header(app, id, room[0]))
            .child(hairline(&app.look))
            .child(part)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let (id, is_wide) = self.place.get();
        let taken = match self.part {
            Part::History => {
                let asked = self
                    .history
                    .as_mut()
                    .map(|history| history.key_pressed(id, event, is_wide, tx));
                match asked {
                    Some(Asked::Done) => true,
                    Some(Asked::Changes) => {
                        self.turn_to(app, Part::Changes);
                        true
                    }
                    Some(Asked::Menu(row)) => {
                        let told = self.history.as_mut().and_then(|it| it.told_at(row));
                        if let (Some(told), Some(history)) = (told, &self.history) {
                            app.open_commit_menu(id, history, row, &told, tx);
                        }
                        true
                    }
                    Some(Asked::FileMenu(at)) => {
                        let reader = self.history.as_ref().and_then(|it| it.reader.as_ref());
                        if let Some(path) = reader.and_then(|it| it.path_at(at)) {
                            let under = Hook::Under(format!("git/{id}/file/{at}"));
                            app.file_menu(id, at, path, Some(under));
                        }
                        true
                    }
                    Some(Asked::Nothing) | None => false,
                }
            }
            Part::Changes => match &mut self.changes {
                Some(changes) => app.changes_key(changes, id, event, tx),
                None => false,
            },
        };
        if taken || event.key == Key::Escape && self.step_back() {
            return News::Some;
        }
        News::None
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let (news, again) = self.take_in(app);
        if let Some(again) = again {
            tx.wake_after_key(SEARCH, again);
        }
        let (id, _) = self.place.get();
        if let Some(history) = &mut self.history {
            history.show_row(id, tx);
        }
        if news {
            // What was read is there or it is not: nothing flies in.
            tx.instant();
            News::Some
        } else {
            News::None
        }
    }

    #[cfg(any(test, feature = "pictures"))]
    fn rests(&mut self, app: &mut App) -> bool {
        let (_, again) = self.take_in(app);
        let is_reading = self.history.as_ref().is_some_and(History::is_busy)
            || self.changes.as_ref().is_some_and(Changes::is_busy);
        again.is_none() && !is_reading
    }
}

/// The page in the panel `id`, when it is that of a repository.
fn page_of(app: &App, id: Id) -> Option<&GitPage> {
    app.page_ref(id)
}

fn page_mut(app: &mut App, id: Id) -> Option<&mut GitPage> {
    within(&mut app.panels, id)
}

/// The history on the page of the panel `id`.
pub fn history_of(app: &App, id: Id) -> Option<&History> {
    page_of(app, id)?.history.as_ref()
}

/// The same, to change it.
pub fn history_mut(app: &mut App, id: Id) -> Option<&mut History> {
    page_mut(app, id)?.history.as_mut()
}

/// The changes on the page of the panel `id`.
pub fn changes_of(app: &App, id: Id) -> Option<&Changes> {
    page_of(app, id)?.changes.as_ref()
}

/// The same, to change them.
pub fn changes_mut(app: &mut App, id: Id) -> Option<&mut Changes> {
    page_mut(app, id)?.changes.as_mut()
}

/// What is beside the history of the panel `id`.
pub fn reader_of(app: &App, id: Id) -> Option<&Reader> {
    history_of(app, id)?.reader.as_ref()
}

/// The same, to change it.
pub fn reader_mut(app: &mut App, id: Id) -> Option<&mut Reader> {
    history_mut(app, id)?.reader.as_mut()
}

/// Whether the page of the panel `id` is wide.
pub fn is_wide(app: &App, id: Id) -> bool {
    page_of(app, id).is_some_and(|page| page.place.get().1)
}

/// The text of a field of the page; that of nowhere once the page is gone.
pub fn field(app: &mut App, id: Id, field: Field) -> &mut TextEdit {
    let page = within::<GitPage>(&mut app.panels, id);
    let text = page.and_then(|page| match field {
        Field::Search => page.history.as_mut()?.typed.as_mut(),
        Field::Summary => Some(&mut page.changes.as_mut()?.summary),
        Field::Body => Some(&mut page.changes.as_mut()?.body),
    });
    match text {
        Some(text) => text,
        None => &mut app.nowhere,
    }
}

/// The window is asked again soon: typing may have paused by then.
pub fn waits(tx: &mut Tx) {
    tx.wake_after_key(SEARCH, Duration::from_millis(260));
}
