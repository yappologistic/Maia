//! The tour of the first start, what a new version brought, and what Maia is.

mod about;
mod drawn;
mod pages;

use maia_config::Command;
use maia_ui::{Button, Dialog as Sheet, Kind, key_caps, line, style};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::keys::caps;
use crate::start::VERSION;
use about::About;
use pages::{NEWS, Page, TOUR};

const NEXT: &str = "tour/next";
const STAGE: &str = "tour/stage";
/// Its size where the window has the room.
const SIZE: [f32; 2] = [680.0, 560.0];

/// The version that What's New is about. One that only mends things leaves it as it is.
const TOLD: &str = "0.8.0";

/// Which pages are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pages {
    /// The tour.
    Tour,
    /// What is new.
    News,
}

impl Pages {
    fn all(self) -> &'static [Page] {
        match self {
            Self::Tour => TOUR,
            Self::News => NEWS,
        }
    }

    const fn command(self) -> Command {
        match self {
            Self::Tour => Command::Welcome,
            Self::News => Command::WhatsNew,
        }
    }
}

/// The pages, open.
pub struct Welcome {
    pages: Pages,
    at: usize,
    /// Whether they came by themselves.
    uncalled: bool,
}

impl Welcome {
    /// `pages` from the first.
    pub fn new(pages: Pages) -> Self {
        Self {
            pages,
            at: 0,
            uncalled: false,
        }
    }

    /// The same at the page `at`.
    #[cfg(any(test, feature = "pictures"))]
    pub fn at(pages: Pages, at: usize) -> Self {
        Self {
            at,
            ..Self::new(pages)
        }
    }

    fn page(&self) -> Option<&'static Page> {
        self.pages.all().get(self.at)
    }

    fn is_last(&self) -> bool {
        self.at + 1 >= self.pages.all().len()
    }

    /// Goes on by a page, or closes after the last.
    fn turn(&mut self, on: bool, app: &mut App, tx: &mut Tx) -> News {
        if on && self.is_last() {
            return self.leave(app);
        }
        self.at = if on {
            self.at + 1
        } else {
            self.at.saturating_sub(1)
        };
        tx.scroll_to_instant(STAGE, 0.0, 0.0);
        // Where the choices were, others are now.
        tx.focus_when_shown(NEXT, false);
        News::Some
    }

    fn leave(&self, app: &mut App) -> News {
        if self.uncalled && !self.is_last() {
            let name = self.pages.command().info().title;
            app.notices
                .say(format!("It is in the command palette: {name}"));
        }
        News::Close
    }

    fn go(on: bool) -> impl Fn(&mut App, &mut Tx) {
        move |app: &mut App, tx: &mut Tx| {
            app.in_dialog(|it: &mut Self, app| it.turn(on, app, tx));
        }
    }

    fn close(app: &mut App, _: &mut Tx) {
        app.in_dialog(|it: &mut Self, app| it.leave(app));
    }

    /// A dot for each page, the one that is shown a little longer.
    fn dots(&self, app: &App) -> El {
        let c = &app.look.colors;
        let count = self.pages.all().len();
        let dots = (0..count).map(|at| {
            let on = at == self.at;
            rune::el()
                .size(if on { 16.0 } else { 6.0 }, 6.0)
                .radius(app.look.corner(3.0))
                .fill(if on { c.accent } else { c.press })
                .motion(app.look.calm())
        });
        rune::row()
            .gap(5.0)
            .items_center()
            .role("img")
            .label(format!("Page {} of {count}", self.at + 1))
            .children(dots)
    }
}

impl Dialog for Welcome {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let (wide, high) = cx.window_size();
        let whole = SIZE[0].min(wide / app.zoom() - 48.0);
        // What is left between the words above and the buttons below: in its middle the page
        // stands, and one that is higher scrolls.
        let middle = SIZE[1].min(high / app.zoom() - 48.0) - 150.0;
        let Some(page) = self.page() else {
            return rune::el();
        };
        let keys = page.commands.iter().filter_map(|command| {
            let keys = caps(&app.keymap, *command);
            let name = line(command.info().title, style::META, look.colors.quiet);
            (!keys.is_empty()).then(|| {
                rune::row()
                    .gap(8.0)
                    .items_center()
                    .child(name)
                    .child(key_caps(look, &keys))
            })
        });
        let keys: Vec<El> = keys.collect();
        let keys = (!keys.is_empty()).then(|| {
            rune::row()
                .w_full()
                .flex_wrap()
                .gaps(8.0, 20.0)
                .justify_center()
                .children(keys)
        });
        let stage = rune::col()
            .key(STAGE)
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(
                rune::col()
                    .w_full()
                    .min_h(middle.max(0.0))
                    .px(20.0)
                    .py(12.0)
                    .gap(20.0)
                    .justify_center()
                    .items_center()
                    .child((page.shows)(app, whole - 40.0))
                    .children(keys),
            );
        let back = Button::new(look, "tour/back", "Back")
            .off(self.at == 0)
            .on_press(Self::go(false))
            .el();
        let next = match (self.at, self.is_last(), self.pages) {
            (_, true, Pages::Tour) => "Start using Maia",
            (_, true, Pages::News) => "Done",
            (0, _, Pages::Tour) => "Get started",
            _ => "Continue",
        };
        Sheet::new(look, "tour", page.title)
            .about(page.words)
            .width(SIZE[0])
            .height(SIZE[1])
            .flush()
            .body([stage])
            .foot([
                self.dots(app),
                rune::spacer(),
                back,
                Button::new(look, NEXT, next)
                    .kind(Kind::Main)
                    .on_press(Self::go(true))
                    .el(),
            ])
            .el(Self::close)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        // A choice on the page has keys of its own.
        if tx.focus_within(STAGE) {
            return News::None;
        }
        match event.key {
            Key::Right | Key::PageDown => self.turn(true, app, tx),
            Key::Left | Key::PageUp => self.turn(false, app, tx),
            _ => News::None,
        }
    }
}

/// The parts of a version as numbers. What is no number counts as none.
fn version(text: &str) -> [u32; 3] {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    std::array::from_fn(|_| {
        let part = parts.next().unwrap_or("");
        let digits = part.find(|letter: char| !letter.is_ascii_digit());
        let digits = part.get(..digits.unwrap_or(part.len()));
        digits.and_then(|part| part.parse().ok()).unwrap_or(0)
    })
}

/// What a start shows by itself: the tour when Maia was never here, and what is new when this
/// person has not been told of it.
fn due(first: bool, seen: &str) -> Option<Pages> {
    if first {
        Some(Pages::Tour)
    } else {
        (version(seen) < version(TOLD)).then_some(Pages::News)
    }
}

impl App {
    /// Shows `pages`.
    fn show_pages(&mut self, pages: Pages, uncalled: bool, tx: &mut Tx) {
        self.look_at_mark();
        self.look_at_setup();
        self.show(Welcome {
            uncalled,
            ..Welcome::new(pages)
        });
        tx.focus_when_shown(NEXT, false);
    }

    /// On a start: the tour or what is new, when it is time for it. That is written down at
    /// once, so that neither comes a second time.
    pub fn greet(&mut self) {
        let first = !self.engines.around.is_known();
        let pages = due(first, &self.saved.seen_version);
        if version(&self.saved.seen_version) < version(VERSION) {
            VERSION.clone_into(&mut self.saved.seen_version);
            self.keep_saved();
        }
        // A window that asks for a file is there for that alone.
        if let Some(pages) = pages.filter(|_| self.picking.is_none()) {
            self.later(|| (), move |app, (), tx| app.show_pages(pages, true, tx));
        }
    }

    pub(super) fn run_welcome(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Welcome => self.show_pages(Pages::Tour, false, tx),
            Command::WhatsNew => self.show_pages(Pages::News, false, tx),
            Command::About => {
                self.look_at_mark();
                self.show(About);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_page_comes_by_itself_once() {
        assert_eq!(due(true, ""), Some(Pages::Tour));
        assert_eq!(due(false, ""), Some(Pages::News));
        assert_eq!(due(false, "0.7.12"), Some(Pages::News));
        assert_eq!(due(false, TOLD), None);
        assert_eq!(due(false, "0.10.0"), None);
        assert_eq!(version("v1.2.3-rc1"), [1, 2, 3]);
        assert_eq!(version("nonsense"), [0, 0, 0]);
        assert!(
            version(TOLD) <= version(VERSION),
            "it is of this version or before"
        );
    }
}
