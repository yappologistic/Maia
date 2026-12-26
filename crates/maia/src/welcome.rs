//! The tour of the first start, what a new version brought, and what Maia is.

mod about;
mod drawn;
mod film;
mod films;
mod ink;
mod pages;

use maia_config::Command;
use maia_ui::{Button, Kind, key_caps, line, style, words};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx, WakeKey};

use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::keys::caps;
use crate::start::VERSION;
use about::About;
use film::Scene;
use ink::Ink;
use pages::{NEWS, Page, TOUR};

const NEXT: &str = "tour/next";
/// What there is to see and to choose, and what scrolls when it is higher than the window.
const STAGE: &str = "tour/stage";
const SCROLLS: &str = "tour/scrolls";
/// Wakes it for the next act of a film.
const ACTS: WakeKey = WakeKey::new(6);
/// How often a film is played before it rests.
const ROUNDS: usize = 4;
/// How wide the window is at least for the words to stand beside the picture.
const BESIDE: f32 = 820.0;
/// Around the picture, and between its edge and what is in it.
const EDGE: f32 = 16.0;
const PAD: f32 = 24.0;
/// The height of the buttons with the room around them.
const FOOT: f32 = 56.0;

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
    play: Play,
    ink: Ink,
}

/// Where the film of a page is.
#[derive(Default)]
struct Play {
    act: usize,
    /// How often it was played to its end.
    rounds: usize,
    /// When the next act begins, on the clock of the window.
    due: Option<f64>,
}

impl Play {
    /// Goes on when it is time; true when there is another act to see. It ends on the act that
    /// tells the most.
    fn go_on(&mut self, page: &Page, still: bool, clock: f64) -> bool {
        let was = self.act;
        let ends = still || self.rounds >= ROUNDS;
        let Some(length) = page.acts.get(self.act).filter(|_| !ends) else {
            (self.act, self.due) = (page.tells, None);
            return self.act != was;
        };
        let due = *self.due.get_or_insert(clock + length);
        if clock >= due {
            self.act = (self.act + 1) % page.acts.len();
            self.rounds += usize::from(self.act == 0);
            self.due = page.acts.get(self.act).map(|length| clock + length);
        }
        self.act != was
    }
}

impl Welcome {
    /// `pages` from the first.
    pub fn new(pages: Pages) -> Self {
        Self {
            pages,
            at: 0,
            uncalled: false,
            play: Play::default(),
            ink: Ink::new(),
        }
    }

    /// The page `at`, at an act of its film.
    #[cfg(any(test, feature = "pictures"))]
    pub fn at(pages: Pages, at: usize, act: usize) -> Self {
        Self {
            at,
            play: Play {
                act,
                due: Some(f64::MAX),
                ..Play::default()
            },
            ..Self::new(pages)
        }
    }

    fn page(&self) -> Option<&'static Page> {
        self.pages.all().get(self.at)
    }

    fn is_last(&self) -> bool {
        self.at + 1 >= self.pages.all().len()
    }

    fn turn_to(&mut self, at: usize, app: &mut App, tx: &mut Tx) -> News {
        self.at = at;
        self.play = Play::default();
        // The page of the themes may have been left with the hand on one.
        app.try_theme(None);
        tx.scroll_to_instant(SCROLLS, 0.0, 0.0);
        // Where the choices were, others are now.
        tx.focus_when_shown(NEXT, false);
        News::Some
    }

    /// Goes on by a page, or closes after the last.
    fn turn(&mut self, on: bool, app: &mut App, tx: &mut Tx) -> News {
        match on {
            true if self.is_last() => self.leave(app),
            true => self.turn_to(self.at + 1, app, tx),
            false => self.turn_to(self.at.saturating_sub(1), app, tx),
        }
    }

    fn leave(&self, app: &mut App) -> News {
        app.try_theme(None);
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

    /// A dot for each page, to go there.
    fn dots(&self, app: &App) -> El {
        let look = &app.look;
        let c = &look.colors;
        let all = self.pages.all();
        let dots = all.iter().enumerate().map(|(at, page)| {
            let on = at == self.at;
            let dot = rune::el()
                .size(if on { 16.0 } else { 6.0 }, 6.0)
                .radius(look.corner(3.0))
                .fill(if on { c.accent } else { c.faint });
            let hit = rune::row()
                .key(format!("tour/page/{at}"))
                .h(24.0)
                .px(3.0)
                .center()
                .radius(look.corner(style::TINY))
                .role("button")
                .a11y_selected(on)
                .child(dot);
            let hit = look.told(hit, page.title, &[]);
            look.answers(hit.focusable(false), None)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.in_dialog(|it: &mut Self, app| it.turn_to(at, app, tx));
                })
        });
        rune::row()
            .items_center()
            .role("group")
            .label(format!("Page {} of {}", self.at + 1, all.len()))
            .children(dots)
    }

    /// The buttons that turn the pages, always in the same place.
    fn foot(&self, app: &App) -> El {
        let look = &app.look;
        let back = (self.at > 0).then(|| {
            Button::new(look, "tour/back", "Back")
                .kind(Kind::Plain)
                .on_press(Self::go(false))
                .el()
        });
        let next = match (self.at, self.is_last(), self.pages) {
            (_, true, Pages::Tour) => "Start using Maia",
            (_, true, Pages::News) => "Done",
            (0, _, Pages::Tour) => "Get started",
            _ => "Continue",
        };
        rune::row()
            .w_full()
            .h(FOOT)
            .gap(6.0)
            .items_center()
            .child(self.dots(app))
            .child(rune::spacer())
            .children(back)
            .child(
                Button::new(look, NEXT, next)
                    .kind(Kind::Main)
                    .on_press(Self::go(true))
                    .el(),
            )
    }

    /// What the page says. The keys of what it is about stand there where they have the room.
    fn words(&self, app: &App, page: &Page, is_roomy: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let keys = page.commands.iter().filter(|_| is_roomy);
        let keys = keys.map(|command| (command.info().title, caps(&app.keymap, *command)));
        let keys: Vec<_> = keys.filter(|(_, keys)| !keys.is_empty()).collect();
        let line_of = |of: El| rune::row().h(26.0).items_center().child(of);
        let keys = (!keys.is_empty()).then(|| {
            let names = keys
                .iter()
                .map(|(name, _)| line_of(line(*name, style::TEXT, c.ink)));
            let caps = keys.iter().map(|(_, keys)| line_of(key_caps(look, keys)));
            rune::row()
                .mt(18.0)
                .gap(16.0)
                .child(rune::col().children(names))
                .child(rune::col().children(caps))
        });
        let title = if self.at == 0 && is_roomy {
            style::HERO
        } else {
            style::LARGE
        };
        rune::col()
            .w_full()
            .child(words(page.title, title, c.ink).role("heading"))
            .child(words(page.words, style::READ, c.quiet).mt(12.0))
            .children(keys)
    }

    /// What there is to see and to choose, in `room` or higher.
    fn picture(&self, app: &App, page: &Page, room: [f32; 2]) -> El {
        let look = &app.look;
        let scene = Scene {
            app,
            act: self.play.act,
            room: room.map(|long| (long - 2.0 * PAD).max(0.0)),
        };
        // The first page is Maia's own sign, and the ink moves behind it.
        let ink = if self.at == 0 {
            let density = app.engines.pictures.density() * app.zoom();
            let ink = self.ink.over(look, room, density);
            Some(ink.pin(Some(0.0), Some(0.0), None, None))
        } else {
            self.ink.rest();
            None
        };
        rune::col()
            .key(STAGE)
            .w(room[0])
            .min_h(room[1])
            .padding(PAD)
            .center()
            .children(ink)
            .child((page.shows)(&scene))
    }
}

impl Dialog for Welcome {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let Some(page) = self.page() else {
            return rune::el();
        };
        let (wide, high) = cx.window_size();
        let insets = cx.chrome_insets();
        let skip = (!self.is_last()).then(|| {
            Button::new(look, "tour/skip", "Skip")
                .kind(Kind::Plain)
                .help("Close", vec!["Esc".into()])
                .on_press(Self::close)
                .el()
        });
        let bar = rune::row()
            .w_full()
            .h(style::BAR)
            .pr(insets.trailing + style::GAP)
            .items_center()
            .justify_end()
            .window_drag()
            .children(skip);
        let is_beside = wide >= BESIDE;
        let words = self.words(app, page, is_beside);
        let below = high - style::BAR;
        let body = if is_beside {
            let side = (wide * 0.4).clamp(330.0, 520.0);
            let room = [wide - side - EDGE, below - EDGE];
            let words = rune::col()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    rune::col()
                        .w_full()
                        .min_h(below - FOOT - EDGE)
                        .justify_center()
                        // The middle for the eye is above the middle.
                        .pb(32.0)
                        .child(words),
                );
            let words = rune::col()
                .w(side)
                .h_full()
                .pl(44.0)
                .pr(36.0)
                .pb(EDGE)
                .child(words)
                .child(self.foot(app));
            let picture = rune::col()
                .key(SCROLLS)
                .size(room[0], room[1])
                .radius(look.corner(style::SHEET))
                .clip_rounded(look.corner(style::SHEET))
                .fill(look.colors.sheet)
                .scroll(ScrollSpec::default())
                .child(self.picture(app, page, room));
            rune::row().w_full().h(below).child(words).child(picture)
        } else {
            let room = [wide - 2.0 * EDGE, (below * 0.62).clamp(220.0, 460.0)];
            let picture = rune::col()
                .radius(look.corner(style::SHEET))
                .clip_rounded(look.corner(style::SHEET))
                .fill(look.colors.sheet)
                .child(self.picture(app, page, room));
            // One after the other, and both scroll.
            let both = rune::col()
                .key(SCROLLS)
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .px(EDGE)
                .gap(20.0)
                .scroll(ScrollSpec::default())
                .child(rune::col().w_full().px(8.0).child(words))
                .child(picture);
            rune::col()
                .w_full()
                .h(below)
                .child(both)
                .child(rune::row().w_full().px(EDGE + 8.0).child(self.foot(app)))
        };
        rune::col()
            .key("tour")
            .role("dialog")
            .label(page.title)
            .pin(Some(0.0), Some(0.0), None, None)
            .size(wide, high)
            .fill(look.colors.desk)
            .modal_tx(false, Self::close)
            .child(bar)
            .child(body)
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

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let Some(page) = self.page() else {
            return News::None;
        };
        let went = self.play.go_on(page, app.look.still, tx.clock());
        if let Some(due) = self.play.due {
            tx.wake_at_key(ACTS, due);
        }
        if went { News::Some } else { News::None }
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
