//! The page of what the person did on GitHub: who they are, their year, and what came lately.
//! `gh` is asked for it, and what it said is kept, so that the page is there at once.

mod card;
mod lately;
mod year;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::time;
use maia_config::Command;
use maia_git::github::{self, Item, ItemFile, ItemKind, Profile, Trouble};
use maia_ui::{Button, IconButton, Kind, empty, hairline, icons, late, live_text, spinner, style};
use rune::{El, Icon, Key, KeyEvent, ScrollSpec, Tx};

use super::Faces;
use crate::app::App;
use crate::dialog::News;
use crate::keys;
use crate::page::Page;
use crate::panel::Panel;
use crate::panels::Id;
use crate::place;
use crate::tab::Moment;

/// From this width on, who the person is has a column of its own.
const WIDE: f32 = 640.0;
/// The widest the page is, where lines are still easy to follow.
const WIDEST: f32 = 960.0;
/// The column of who the person is, and the room beside it.
const CARD: f32 = 232.0;
const GUTTER: f32 = 32.0;
/// Rows the keyboard goes by with a page.
const PAGE: isize = 8;

/// What GitHub said, one for the window: every tab shows the same person.
#[derive(Default)]
pub struct GitHub {
    page: Option<github::Page>,
    /// The pictures on it. Whoever opens the page has GitHub asked for all that is there, so
    /// these don't wait for the setting about the authors of commits.
    faces: Option<Faces>,
    /// The projects on this computer, which are looked up once.
    projects: Vec<PathBuf>,
    looking: Option<Receiver<Vec<PathBuf>>>,
}

impl GitHub {
    fn profile(&self) -> Option<&Arc<Profile>> {
        self.page.as_ref()?.profile()
    }

    /// Has the page read only what was kept, as if there were no `gh`.
    #[cfg(any(test, feature = "pictures"))]
    pub fn hold(&mut self, ours: &Path, wake: maia_base::Wake) {
        let none = maia_base::tool::Tools::stand_ins(Path::new("/nonexistent"));
        self.page = Some(github::Page::new(ours.join("github"), &none, wake));
    }

    fn trouble(&self) -> Option<Trouble> {
        self.page.as_ref()?.trouble()
    }
}

/// A row beside the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// Who the person is, where that has no column of its own.
    Card,
    Year,
    /// The month that the items below are of.
    Month(usize),
    Item(usize),
    /// Nothing was done in the last year.
    Nothing,
}

/// The page in a tab.
#[derive(Default)]
pub struct GitHubPage {
    id: Cell<Option<Id>>,
    is_wide: Cell<bool>,
    /// The item the keyboard is at.
    at: Option<usize>,
    profile: Option<Arc<Profile>>,
    rows: Vec<Row>,
    /// The files of the commit the keyboard is at, once they are known.
    files: Option<Vec<ItemFile>>,
    trouble: Option<Trouble>,
    is_busy: bool,
    /// Counts what changes the rows.
    version: u64,
}

/// The page that belongs to a place which is no folder.
pub fn page_of_place(path: &Path) -> Option<Box<dyn Page>> {
    place::is_github(path).then(|| Box::new(GitHubPage::default()) as Box<dyn Page>)
}

impl GitHubPage {
    fn lay(&mut self) {
        self.version += 1;
        self.rows.clear();
        let Some(profile) = &self.profile else { return };
        self.rows.extend([Row::Card, Row::Year]);
        let mut month = String::new();
        for (at, item) in profile.items.iter().enumerate() {
            let this = time::format(item.time, "%Y-%m");
            if this != month {
                self.rows.push(Row::Month(at));
                month = this;
            }
            self.rows.push(Row::Item(at));
        }
        if profile.items.is_empty() {
            self.rows.push(Row::Nothing);
        }
        self.at = self
            .at
            .filter(|&at| at < profile.items.len())
            .or_else(|| (!profile.items.is_empty()).then_some(0));
    }

    fn item(&self, at: usize) -> Option<&Item> {
        self.profile.as_ref()?.items.get(at)
    }

    fn go_to(&mut self, at: usize) {
        if self.at != Some(at) {
            self.at = Some(at);
            self.files = None;
            self.version += 1;
        }
    }

    fn step(&mut self, by: isize, tx: &mut Tx) {
        let count = self.profile.as_ref().map_or(0, |it| it.items.len());
        let (Some(at), Some(id)) = (self.at, self.id.get()) else {
            return;
        };
        let to = at.saturating_add_signed(by).min(count.saturating_sub(1));
        self.go_to(to);
        tx.scroll_into_view_in(list_key(id), row_key(Row::Item(to)));
        if to == 0 {
            tx.scroll_to(list_key(id), 0.0, 0.0);
        }
    }

    /// Takes in what came, without what needs the window.
    fn take_in(&mut self, app: &mut App) -> bool {
        let is_new = app.poll_github();
        let github = &mut app.git.github;
        let profile = github.profile().cloned();
        let is_same = match (&self.profile, &profile) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        let mut news = is_new || !is_same;
        if !is_same {
            // The keyboard stays at what it was at, though more may be above it by now.
            let was = self.at.and_then(|at| self.item(at).cloned());
            self.profile = profile;
            let items = self.profile.iter().flat_map(|it| it.items.iter());
            if let Some(at) = was.and_then(|was| items.enumerate().find(|it| *it.1 == was)) {
                self.at = Some(at.0);
            }
            self.files = None;
            self.lay();
        }
        let is_busy = github.page.as_ref().is_some_and(github::Page::is_busy);
        news |= std::mem::replace(&mut self.is_busy, is_busy) != is_busy;
        let trouble = github.trouble();
        news |= std::mem::replace(&mut self.trouble, trouble) != trouble;
        if self.files.is_none()
            && let (Some(profile), Some(at)) = (&self.profile, self.at)
            && let (Some(page), Some(item)) = (&mut github.page, profile.items.get(at))
            && let Some(files) = page.files(item)
        {
            self.files = Some(files.to_vec());
            self.version += 1;
            news = true;
        }
        news
    }

    /// Asks for what is missing, or says that it is on its way.
    fn nothing(&self, app: &App) -> El {
        let look = &app.look;
        let Some(trouble) = self.trouble else {
            let wait = rune::row()
                .gap(8.0)
                .items_center()
                .child(spinner(look, 16.0, look.colors.quiet))
                .child(live_text(
                    "Asking GitHub\u{2026}".to_owned(),
                    style::TEXT,
                    look.colors.quiet,
                ));
            return late(look, wait);
        };
        let [what, why] = trouble.explained();
        let again = Button::new(look, "github/again", "Try Again")
            .kind(Kind::Quiet)
            .on_press(|app: &mut App| app.refresh_github());
        empty(look, &icons::GLOBE, what, why, Some(again))
    }

    fn foot(&self, app: &App, width: f32) -> El {
        let look = &app.look;
        let c = &look.colors;
        let page = app.git.github.page.as_ref();
        let status = page.map(|page| page.status(time::now()));
        let again = if self.is_busy {
            rune::row()
                .size(24.0, 24.0)
                .center()
                .child(spinner(look, 12.0, c.quiet))
        } else {
            IconButton::new(look, "github/refresh", &icons::REFRESH_CW, "Ask Again")
                .keys(keys::caps(&app.keymap, Command::Refresh))
                .size(24.0)
                .on_press(|app: &mut App| app.refresh_github())
                .el()
        };
        rune::row()
            .size(width, style::FOOT)
            .pl(16.0)
            .pr(12.0)
            .gap(8.0)
            .items_center()
            .role("status")
            .child(
                live_text(status.unwrap_or_default(), style::META, c.quiet)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            )
            .child(rune::el().grow(1.0))
            .child(again)
    }

    /// The row at `at` of the page in the panel `id`.
    fn row_at(app: &App, id: Id, at: usize) -> Option<(&Self, Row)> {
        let page = app.page_ref::<Self>(id)?;
        Some((page, *page.rows.get(at)?))
    }

    /// The rows beside the card, `width` wide.
    fn lately(&self, id: Id, width: f32, has_keys: bool) -> El {
        rune::col()
            .key("rows")
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                self.rows.len(),
                lately::HIGH,
                move |app: &App, at| {
                    let row = Self::row_at(app, id, at);
                    row.map(|(_, row)| row_key(row)).unwrap_or_default().into()
                },
                move |app: &App, at| match Self::row_at(app, id, at) {
                    Some((page, row)) => rune::row()
                        .w_full()
                        .child(page.row(app, row, width, has_keys)),
                    None => rune::el(),
                },
            )
            .virtual_rows_version((id, self.version, self.is_wide.get()))
    }

    fn row(&self, app: &App, row: Row, width: f32, has_keys: bool) -> El {
        let Some(profile) = &self.profile else {
            return rune::el();
        };
        match row {
            Row::Card if self.is_wide.get() => rune::el().h(20.0),
            Row::Card => card::short(app, profile, width),
            Row::Year => year::view(app, profile, width),
            Row::Month(at) => lately::month(app, profile, at),
            Row::Item(at) => lately::item(app, self, profile, at, has_keys, width),
            Row::Nothing => empty(
                &app.look,
                &icons::CALENDAR_DAYS,
                "Nothing in the last year yet",
                "",
                None,
            ),
        }
    }
}

fn list_key(id: Id) -> String {
    format!("github/{id}/lately")
}

fn row_key(row: Row) -> String {
    match row {
        Row::Card => "card".into(),
        Row::Year => "year".into(),
        Row::Month(at) => format!("month/{at}"),
        Row::Item(at) => format!("item/{at}"),
        Row::Nothing => "nothing".into(),
    }
}

impl Page for GitHubPage {
    fn title(&self) -> String {
        "GitHub".into()
    }

    fn icon(&self) -> &'static Icon {
        &icons::GLOBE
    }

    fn view(&self, app: &App, panel: &Panel, room: [f32; 2]) -> El {
        let id = panel.id;
        let look = &app.look;
        self.id.set(Some(id));
        let is_wide = room[0] >= WIDE;
        self.is_wide.set(is_wide);
        let high = (room[1] - style::FOOT - 1.0).max(0.0);
        let body = rune::row().size(room[0], high).justify_center();
        let Some(profile) = &self.profile else {
            return rune::col()
                .size(room[0], room[1])
                .child(body.items_center().child(self.nothing(app)));
        };
        let has_keys = app.panels.active() == id;
        let block = (room[0] - 48.0).min(WIDEST);
        let margin = ((room[0] - block) / 2.0).floor();
        let (width, ends) = if is_wide {
            // The bar of the scrolling column is at the edge of the panel.
            (block - CARD - GUTTER, margin)
        } else {
            (room[0] - 32.0, 16.0)
        };
        let list = rune::col()
            .key(list_key(id))
            .grow(1.0)
            .min_w(0.0)
            .h(high)
            .scroll(ScrollSpec::default())
            .pr(ends)
            .pl(if is_wide { GUTTER } else { 16.0 })
            .pb(24.0)
            .child(self.lately(id, width, has_keys));
        let card = is_wide.then(|| {
            rune::col()
                .key(format!("github/{id}/card"))
                .size(margin + CARD, high)
                .pl(margin)
                .scroll(ScrollSpec::default())
                .child(card::whole(app, profile, CARD))
        });
        rune::col()
            .size(room[0], room[1])
            .child(body.children(card).child(list))
            .child(hairline(look))
            .child(self.foot(app, room[0]))
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if tx.text_focused() {
            return News::None;
        }
        let has_mods = !keys::plain(event.mods);
        match &event.key {
            Key::Up if !has_mods => self.step(-1, tx),
            Key::Down if !has_mods => self.step(1, tx),
            Key::PageUp => self.step(-PAGE, tx),
            Key::PageDown => self.step(PAGE, tx),
            Key::Home if !has_mods => self.step(isize::MIN, tx),
            Key::End if !has_mods => self.step(isize::MAX, tx),
            Key::Enter if !has_mods => self.open(app, false),
            Key::Text(typed) if !has_mods && typed.eq_ignore_ascii_case("o") => {
                self.open(app, true);
            }
            _ => return News::None,
        }
        News::Some
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        if self.take_in(app) {
            tx.instant();
            News::Some
        } else {
            News::None
        }
    }

    #[cfg(any(test, feature = "pictures"))]
    fn rests(&mut self, app: &mut App) -> bool {
        self.take_in(app);
        let commit = self.at.and_then(|at| self.item(at));
        let waits = commit.is_some_and(|item| item.hash.is_some()) && self.files.is_none();
        !self.is_busy && app.git.github.looking.is_none() && !waits
    }
}

impl GitHubPage {
    /// Opens what the keyboard is at: a commit in the history of its work tree here, another
    /// thing as the folder of its repository, and what is not on this computer on the web.
    fn open(&self, app: &mut App, on_web: bool) {
        if let Some(item) = self.at.and_then(|at| self.item(at)) {
            let here = self.profile.as_ref();
            let here = here.and_then(|it| it.clone_of(&item.repository));
            let here = here.map(Path::to_owned).filter(|_| !on_web);
            app.open_of_github(self.id.get(), item.clone(), here);
        }
    }
}

impl App {
    /// Goes to the page of what the person did on GitHub.
    pub(super) fn show_github(&mut self) {
        let id = self.panels.active();
        if !place::is_github(&self.tab().path) {
            self.go(id, Moment::new(place::GITHUB.into()));
        }
    }

    /// Asks GitHub once more.
    fn refresh_github(&mut self) {
        let github = &mut self.git.github;
        if let Some(page) = &mut github.page {
            page.refresh(&github.projects);
        }
    }

    /// Asks when the page in front is that of GitHub. True when it is.
    pub(super) fn refresh_if_github(&mut self) -> bool {
        let is_shown = place::is_github(&self.tab().path);
        if is_shown {
            self.refresh_github();
        }
        is_shown
    }

    fn poll_github(&mut self) -> bool {
        if self.git.github.page.is_none() {
            let around = &self.engines.around;
            let folder = around.ours.join("github");
            let wake = self.engines.bell.wake();
            self.git.github.page = Some(github::Page::new(folder, &around.tools, wake));
            self.git.github.faces = Some(Faces::new(&self.engines));
            let kept = around.state.join("projects");
            let known = move || maia_find::projects::known(&kept);
            self.git.github.looking = Some(self.engines.long_errand(known));
        }
        let github = &mut self.git.github;
        let has_faces = github.faces.as_mut().is_some_and(|faces| faces.poll(true));
        match github.looking.as_ref().map(Receiver::try_recv) {
            Some(Err(TryRecvError::Empty)) => return has_faces,
            Some(Ok(projects)) => github.projects = projects,
            Some(Err(TryRecvError::Disconnected)) | None => {}
        }
        github.looking = None;
        let page = github.page.as_mut();
        page.is_some_and(|page| page.poll(&github.projects)) | has_faces
    }

    fn open_of_github(&mut self, id: Option<Id>, item: Item, here: Option<PathBuf>) {
        match (here, id) {
            (Some(root), Some(id)) => {
                if let (ItemKind::Commit, Some(hash)) = (item.kind, item.hash) {
                    self.git.wanted = Some((root.clone(), hash));
                }
                self.go(id, Moment::new(root));
            }
            _ if !item.address.is_empty() => self.open_web(&item.address),
            _ => self
                .notices
                .complain("This is not on GitHub, and not on this computer"),
        }
    }

    /// Shows the commit that a folder was opened for, now that its repository is known.
    pub(super) fn show_wanted_commit(&mut self, tx: &mut Tx) {
        let Some((root, _)) = &self.git.wanted else {
            return;
        };
        let tab = self.tab();
        if tab.path != *root {
            self.git.wanted = None;
        } else if tab.status().is_some()
            && let Some((_, hash)) = self.git.wanted.take()
        {
            self.show_commit(&hash, tx);
        }
    }
}
