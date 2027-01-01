//! The tour of the first start: five steps in one sheet, and in one of them things to do.

use maia_config::Command;
use maia_ui::{Button, Kind, Look, Whence, line, style, words};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx, WakeKey};

use super::films::{self, Film, MORE, Player};
use super::ink::Ink;
use super::parts::{self, heading};
use super::practice::{PLAY, Practice};
use super::steps::{behaves, extras, looks};
use crate::app::App;
use crate::chrome;
use crate::dialog::{Dialog, News};

/// The button that goes on, which has the keyboard where nothing else has a use for it.
const NEXT: &str = "tour/next";
/// What there is to choose, which has keys of its own.
const CHOICES: &str = "tour/choices";
/// What scrolls when it is higher than the window.
const SCROLLS: &str = "tour/scrolls";
/// Wakes it for what comes by itself.
const ACTS: WakeKey = WakeKey::new(6);

/// From this size on the parts of a step stand beside each other, and the steps in the bar.
const WIDE: f32 = 820.0;
const HIGH: f32 = 480.0;
/// The height of the buttons with the room around them.
const FOOT: f32 = 60.0;
/// Around what is in the sheet.
const PAD: f32 = 32.0;
/// The most a small window is wide: more is no longer taken in at a look.
const MOST: f32 = 1000.0;
/// Between the edge of a line that can be pressed and what is in it, which stands under the
/// heading.
pub(super) const INSET: f32 = 10.0;
/// The most the sheet is wide and high. In a larger window it stands in the middle, so that all of
/// a step, and the buttons under it, stay together.
const SHEET: [f32; 2] = [1280.0, 860.0];
/// From this size on the small window stands beside what is chosen, where it is not over it.
const BESIDE: [f32; 2] = [600.0, 340.0];
/// From this height on it stands over it.
const OVER: f32 = 500.0;
/// A foot narrower than this has no dots, and the bar at the top says the step alone.
const DOTS: f32 = 360.0;
/// In one narrower than this the last button is a single word.
const SPARE: f32 = 260.0;

/// A step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Welcome,
    Look,
    Behave,
    Try,
    Ready,
}

impl Step {
    pub const ALL: [Self; 5] = [
        Self::Welcome,
        Self::Look,
        Self::Behave,
        Self::Try,
        Self::Ready,
    ];

    /// What it is called.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Welcome => "Welcome",
            Self::Look => "Make it yours",
            Self::Behave => "How it behaves",
            Self::Try => "Try it",
            Self::Ready => "Ready",
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Welcome => {
                "A file manager for the keyboard, and for the mouse where that is quicker."
            }
            Self::Look => "The small window shows what you choose. All of it is in Options later.",
            Self::Behave => "Watch the small window as you choose.",
            Self::Try => {
                "Four things that Maia is for. Use your keys in the small window, or press a line."
            }
            Self::Ready => "These can wait, and are in Options when you want them.",
        }
    }

    /// What has the keyboard as one comes to it.
    pub(crate) const fn first(self) -> &'static str {
        match self {
            Self::Try => PLAY,
            _ => NEXT,
        }
    }

    fn at(self) -> usize {
        Self::ALL.iter().position(|step| *step == self).unwrap_or(0)
    }

    fn moved(self, on: bool) -> Option<Self> {
        let at = self.at();
        let to = if on { at + 1 } else { at.checked_sub(1)? };
        Self::ALL.get(to).copied()
    }
}

/// The tour, open.
pub struct Tour {
    step: Step,
    /// Whether it came by itself.
    uncalled: bool,
    /// Where the step came from, once one has turned to it.
    from: Option<Whence>,
    /// What plays on this step.
    film: Player,
    /// What there is more to find, and is shown.
    more: usize,
    pub(super) practice: Practice,
    ink: Ink,
}

impl Tour {
    /// The tour from its beginning.
    pub fn new(uncalled: bool) -> Self {
        Self {
            step: Step::Welcome,
            uncalled,
            from: None,
            film: Player::new(&films::LOOK),
            more: 0,
            practice: Practice::new(),
            ink: Ink::new(),
        }
    }

    /// The tour at `step`.
    #[cfg(any(test, feature = "pictures"))]
    pub fn at(step: Step, app: &App) -> Self {
        let mut it = Self::new(false);
        it.step = step;
        it.film = Player::still(it.shown(app));
        it
    }

    /// The same with the thing more to find `more`.
    #[cfg(any(test, feature = "pictures"))]
    pub fn at_more(more: usize, app: &App) -> Self {
        let mut it = Self::at(Step::Ready, app);
        it.more = more;
        it.film = Player::still(it.shown(app));
        it
    }

    /// Has these commands run in the small window and this typed there.
    #[cfg(any(test, feature = "pictures"))]
    pub fn tried(&mut self, commands: &[Command], typed: &str) -> News {
        for command in commands {
            self.practice.run(*command);
        }
        self.practice.little.write(typed);
        News::Some
    }

    /// Whether the ink is to move.
    #[cfg(test)]
    pub fn ink_moves(&self) -> bool {
        self.ink.moves()
    }

    /// What of the things to do is done.
    #[cfg(test)]
    pub fn done(&self) -> [bool; 4] {
        self.practice.done
    }

    /// The step to try things in, as it shows how one goes after so many acts.
    #[cfg(any(test, feature = "pictures"))]
    pub fn show_how(&mut self, acts: usize) -> News {
        self.practice.show_at(acts);
        News::Some
    }

    /// The same with all of them done.
    #[cfg(any(test, feature = "pictures"))]
    pub fn all_done(&mut self) -> News {
        self.practice.done = [true; 4];
        News::Some
    }

    /// The film that belongs to what is shown and chosen.
    fn shown(&self, app: &App) -> &'static Film {
        let set = &app.settings;
        match self.step {
            Step::Behave if !set.single_click => &films::TWO_CLICKS,
            Step::Behave if set.single_click_folders_only => &films::ONE_FOR_FOLDERS,
            Step::Behave => &films::ONE_CLICK,
            Step::Ready => MORE.get(self.more).map_or(&films::GIT, |more| more.film),
            _ => &films::LOOK,
        }
    }

    fn turn_to(&mut self, step: Step, app: &mut App, tx: &mut Tx) {
        if step == self.step {
            return;
        }
        let is_on = step.at() > self.step.at();
        self.from = Some(if is_on { Whence::Right } else { Whence::Left });
        self.step = step;
        self.film = Player::new(self.shown(app));
        self.practice.stir(tx.clock());
        if step != Step::Welcome {
            self.ink.rest();
        }
        // The step of the themes may have been left with the hand on one.
        app.try_theme(None);
        tx.scroll_to_instant(SCROLLS, 0.0, 0.0);
        tx.focus_when_shown(step.first(), false);
    }

    /// Goes on by a step, or closes after the last.
    fn turn(&mut self, on: bool, app: &mut App, tx: &mut Tx) -> News {
        match self.step.moved(on) {
            Some(step) => self.turn_to(step, app, tx),
            None if on => return self.leave(app),
            None => {}
        }
        News::Some
    }

    fn leave(&self, app: &mut App) -> News {
        app.try_theme(None);
        if self.uncalled && self.step != Step::Ready {
            let name = Command::Welcome.info().title;
            app.notices
                .say(format!("“{name}” in the command palette shows it again"));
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

    /// The steps: by their names where there is room, else as dots.
    fn steps(&self, look: &Look, by_name: bool) -> El {
        let c = &look.colors;
        let steps = Step::ALL.map(|step| {
            let is_at = step == self.step;
            let tab = rune::row()
                .key(format!("tour/step/{}", step.at()))
                .center()
                .role("tab")
                .label(step.name())
                .a11y_selected(is_at)
                .focus_selected(is_at)
                .radius(look.corner(style::CONTROL));
            let tab = if by_name {
                let ink = if is_at { c.ink } else { c.quiet };
                let name = line(step.name(), look.label(), ink).a11y_hidden();
                look.answers(tab.h(28.0).px(12.0), is_at.then_some(look.chosen()))
                    .child(name)
            } else {
                let dot = rune::el()
                    .size(if is_at { 18.0 } else { 6.0 }, 6.0)
                    .radius(look.corner(3.0))
                    .fill(if is_at { c.accent } else { c.faint });
                look.answers(tab.h(24.0).min_w(24.0), None).child(dot)
            };
            tab.on_press(move |app: &mut App, tx: &mut Tx| {
                app.in_dialog(|it: &mut Self, app| {
                    it.turn_to(step, app, tx);
                    News::Some
                });
            })
        });
        rune::row()
            .gap(if by_name { 4.0 } else { 0.0 })
            .ml(if by_name { 0.0 } else { -5.0 })
            .items_center()
            .role("tablist")
            .label(format!(
                "Step {} of {}",
                self.step.at() + 1,
                Step::ALL.len()
            ))
            .focus_group()
            .children(steps)
    }

    fn bar(&self, app: &App, cx: &Cx<App>, by_name: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let [leading, trailing, high] = chrome::page_bar(app, cx);
        let skip = (self.step != Step::Ready).then(|| {
            Button::new(look, "tour/skip", "Skip")
                .kind(Kind::Plain)
                .help("Close the tour", vec!["Esc".into()])
                .on_press(Self::close)
                .el()
        });
        let end = rune::row()
            .grow(1.0)
            .flex_basis(0.0)
            .justify_end()
            .children(skip);
        let bar = rune::row()
            .w_full()
            .h(high)
            .pl(leading + style::GAP)
            .pr(trailing + style::GAP)
            .items_center()
            .window_drag();
        if by_name {
            return bar
                .child(rune::el().grow(1.0).flex_basis(0.0))
                .child(self.steps(look, true))
                .child(end);
        }
        let at = format!("{} of {}", self.step.at() + 1, Step::ALL.len());
        bar.gap(8.0)
            .child(line(at, style::TEXT, c.quiet).pl(8.0))
            .child(line(self.step.name(), look.label(), c.ink).min_w(0.0))
            .child(end)
    }

    /// The buttons that turn the steps, always in the same place.
    fn foot(&self, look: &Look, wide: f32, by_name: bool) -> El {
        let back = Button::new(look, "tour/back", "Back")
            .kind(Kind::Plain)
            .on_press(Self::go(false))
            .el();
        let next = if self.step == Step::Ready {
            if wide < SPARE {
                "Start"
            } else {
                "Start using Maia"
            }
        } else {
            "Continue"
        };
        let next = Button::new(look, NEXT, next)
            .kind(Kind::Main)
            .on_press(Self::go(true))
            .el();
        rune::row()
            .w_full()
            .h(FOOT)
            .px(if by_name { PAD } else { 14.0 })
            .gap(8.0)
            .items_center()
            .children((!by_name && wide >= DOTS).then(|| self.steps(look, false)))
            .child(rune::spacer())
            .child(back)
            .child(next)
    }

    /// The first step: Maia's own sign, and the ink that moves behind it.
    fn hero(&self, app: &App, room: [f32; 2], is_wide: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let ink = self.ink.over(app, room);
        let begin = Button::new(look, NEXT, "Get started")
            .kind(Kind::Main)
            .on_press(Self::go(true))
            .el();
        let out = Button::new(look, "tour/out", "Use Maia as it is")
            .kind(Kind::Plain)
            .on_press(Self::close)
            .el();
        let is_low = !is_wide && room[1] < 340.0;
        let side = match (is_wide, is_low) {
            (true, _) => 176.0,
            (_, true) => 56.0,
            _ => 88.0,
        };
        let sign = rune::row()
            .size(side, side)
            .center()
            .child(parts::mark(app, side * 0.72));
        let sign = look.float(sign, side * 0.22);
        let title = if is_wide { style::HERO } else { style::LARGE };
        let said = rune::col()
            .max_w(400.0)
            .child(words("Welcome to Maia", title, c.ink).role("heading"))
            .child(words(Step::Welcome.words(), style::READ, c.quiet).mt(12.0))
            .child(
                rune::row()
                    .mt(if is_wide { 32.0 } else { 16.0 })
                    .gap(8.0)
                    .flex_wrap()
                    .child(begin)
                    .child(out),
            );
        let both = if is_wide {
            rune::row()
                .size(room[0], room[1])
                .pl(room[0] * 0.08)
                .items_center()
                // The middle for the eye is above the middle.
                .pb(room[1] * 0.04)
                .child(said.w(room[0] * 0.42))
                .child(rune::row().grow(1.0).justify_center().child(sign))
        } else {
            rune::col()
                .w(room[0])
                .min_h(room[1])
                .padding(if is_low { 16.0 } else { 24.0 })
                .gap(if is_low { 12.0 } else { 24.0 })
                .justify_center()
                // The way on is worth more than the sign.
                .children((room[1] >= 230.0).then_some(sign))
                .child(said)
        };
        rune::el()
            .size(room[0], room[1])
            .child(ink.pin(Some(0.0), Some(0.0), None, None))
            .child(if is_wide {
                both
            } else {
                scrolls(both).size(room[0], room[1])
            })
    }

    /// The small window on its ground, in `room`, with `under` it.
    fn stage(&self, app: &App, [wide, high]: [f32; 2], tight: bool, under: Option<El>) -> El {
        let look = &app.look;
        let pad = if tight { 10.0 } else { 24.0 };
        let foot = if under.is_some() { 30.0 } else { 0.0 };
        // What is pressed hangs over its lower edge.
        let below = foot + if tight && under.is_some() { 8.0 } else { 10.0 };
        let across = (wide - 2.0 * pad).min(MOST);
        let room = [
            across,
            // Never as high as it is wide: it is a window.
            (high - 2.0 * pad - below).min(across * 0.75),
        ];
        let play = if self.step == Step::Try {
            self.practice.el(app, room)
        } else {
            self.film.el(app, room, false)
        };
        let ink = (self.step == Step::Try && self.practice.is_all_done()).then(|| {
            let ink = self.ink.over(app, [wide, high]);
            ink.pin(Some(0.0), Some(0.0), None, None)
        });
        rune::col()
            .size(wide, high)
            .shrink_by(0.0)
            .clip_soft(0.0)
            .center()
            .gap(if tight { 6.0 } else { 12.0 })
            .fill(parts::ground(look))
            .children(ink)
            .child(play)
            .children(under.map(|under| rune::row().h(foot - 6.0).items_center().child(under)))
    }

    /// The heading of the step and what it says.
    fn said(&self, app: &App) -> El {
        let look = &app.look;
        rune::col()
            .w_full()
            .gap(10.0)
            .child(heading(look, self.step.name()))
            .child(words(self.step.words(), style::READ, look.colors.quiet))
    }

    /// What there is to choose on the step, `room` wide.
    fn choices(&self, app: &App, room: f32) -> El {
        let all = match self.step {
            Step::Look => looks(app, room),
            Step::Behave => behaves(app, room),
            Step::Ready => self.ready(app, room),
            Step::Try => {
                let fit = if room >= WIDE - 200.0 { 2.0 } else { 1.0 };
                let all = room + 2.0 * INSET;
                let tasks = self.practice.tasks(app, (all / fit).floor());
                rune::row().w(all).ml(-INSET).flex_wrap().children(tasks)
            }
            Step::Welcome => rune::el(),
        };
        rune::col().key(CHOICES).w_full().child(all)
    }

    /// The small window over the whole width, and the words and the choices under it.
    fn over_and_under(&self, app: &App, [wide, high]: [f32; 2]) -> El {
        let share = if self.step == Step::Look { 0.46 } else { 0.56 };
        let stage = (high * share).clamp(210.0, 600.0);
        let gap = 40.0;
        let room = wide - 2.0 * PAD - 300.0 - gap;
        let under = rune::row()
            .w_full()
            .px(PAD)
            .py(26.0)
            .gap(gap)
            .items_start()
            .child(rune::col().w(300.0).child(self.said(app)))
            .child(rune::col().w(room).child(self.choices(app, room)));
        rune::col()
            .size(wide, high)
            .child(self.stage(app, [wide, stage], false, None))
            .child(scrolls(under).w_full().grow(1.0).min_h(0.0))
    }

    /// The words and the choices at the left, and the small window beside them.
    fn side_by_side(&self, app: &App, [wide, high]: [f32; 2], is_roomy: bool) -> El {
        let side = if is_roomy {
            (wide * 0.36).clamp(330.0, 440.0)
        } else {
            (wide * 0.47).min(360.0)
        };
        let (pad, gap) = if is_roomy { (PAD, 24.0) } else { (18.0, 14.0) };
        let inner = side - pad - gap;
        let said = if is_roomy {
            self.said(app)
        } else {
            self.only_words(app)
        };
        let left = rune::col()
            .w(side)
            .pl(pad)
            .pr(gap)
            .py(if is_roomy { pad } else { 16.0 })
            .gap(if is_roomy { 20.0 } else { 10.0 })
            .child(said)
            .child(self.choices(app, inner));
        let left = scrolls(left)
            .pin(Some(0.0), Some(0.0), None, None)
            .size(side, high);
        let under = (self.step == Step::Try).then(|| self.practice.told(app));
        let stage = self.stage(app, [wide - side, high], !is_roomy, under).pin(
            Some(side),
            Some(0.0),
            None,
            None,
        );
        let both = rune::el().size(wide, high);
        // One reads and tabs from the small window to what there is to do in it.
        if self.step == Step::Try {
            both.child(stage).child(left)
        } else {
            both.child(left).child(stage)
        }
    }

    /// What the step says, where its name is in the bar already.
    fn only_words(&self, app: &App) -> El {
        words(self.step.words(), style::READ, app.look.colors.quiet)
    }

    /// All of it one below the other, where there is no room for more.
    fn below_each_other(&self, app: &App, [wide, high]: [f32; 2]) -> El {
        let inner = wide - 32.0;
        let stage = (high * 0.58).clamp(150.0, 340.0);
        let under = (self.step == Step::Try).then(|| self.practice.told(app));
        let all = rune::col()
            .w_full()
            .child(self.stage(app, [wide, stage], true, under))
            .child(
                rune::col()
                    .w_full()
                    .padding(16.0)
                    .gap(16.0)
                    .child(self.only_words(app))
                    .child(self.choices(app, inner)),
            );
        scrolls(all).size(wide, high)
    }

    fn ready(&self, app: &App, room: f32) -> El {
        let look = &app.look;
        let c = &look.colors;
        let more = MORE.iter().enumerate().map(|(at, more)| {
            let is_at = at == self.more;
            let said = rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(line(more.name, look.label(), c.ink))
                .child(words(more.about, style::META, c.quiet));
            let row = rune::row()
                .key(format!("tour/more/{at}"))
                .w_full()
                .px(INSET)
                .py(7.0)
                .gap(12.0)
                .items_center()
                .radius(look.corner(style::MENU))
                .role("radio")
                .label(format!("{}. {}", more.name, more.about))
                .checked(is_at)
                .focus_selected(is_at)
                .child(parts::badge(look, more.icon, 32.0))
                .child(said);
            look.answers(row, is_at.then_some(look.chosen())).on_press(
                move |app: &mut App, _: &mut Tx| {
                    app.in_dialog(|it: &mut Self, app| {
                        it.more = at;
                        it.film = Player::new(it.shown(app));
                        News::Some
                    });
                },
            )
        });
        let more = rune::col()
            .w(room + 2.0 * INSET)
            .ml(-INSET)
            .gap(2.0)
            .role("radiogroup")
            .label("More to find")
            .focus_group()
            .children(more);
        rune::col()
            .w_full()
            .gap(8.0)
            .child(extras(app))
            .child(parts::part(look, "More to find").mt(12.0))
            .child(more)
    }
}

/// `el`, which scrolls where it is higher than its room.
fn scrolls(el: El) -> El {
    rune::col()
        .key(SCROLLS)
        .scroll(ScrollSpec::default())
        // There is more where it ends in the middle of a line.
        .scroll_edge_fade(24.0)
        .child(el.shrink_by(0.0))
}

/// The size of the sheet in a window.
pub(super) fn sheet_in(look: &Look, wide: f32, high: f32) -> [f32; 2] {
    [
        (wide - 2.0 * style::GAP).min(SHEET[0]),
        (high - chrome::page_bar_high(look) - style::GAP).min(SHEET[1]),
    ]
}

/// The sheet in what the bar leaves of the window.
pub(super) fn in_the_middle(sheet: El) -> El {
    rune::row()
        .w_full()
        .grow(1.0)
        .pb(style::GAP)
        .center()
        .child(sheet)
}

impl Dialog for Tour {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let (wide, high) = cx.window_size();
        let is_wide = wide >= WIDE && high >= HIGH;
        let sheet = sheet_in(look, wide, high);
        let is_first = self.step == Step::Welcome;
        let room = [sheet[0], sheet[1] - if is_first { 0.0 } else { FOOT }];
        let step = match self.step {
            Step::Welcome => self.hero(app, room, is_wide),
            Step::Look | Step::Behave if is_wide && room[1] >= OVER => {
                self.over_and_under(app, room)
            }
            _ if room[0] >= BESIDE[0] && room[1] >= BESIDE[1] => {
                self.side_by_side(app, room, is_wide && room[1] >= OVER)
            }
            _ => self.below_each_other(app, room),
        };
        let step = rune::el()
            .key(format!("tour/at/{}", self.step.at()))
            .size(room[0], room[1])
            .child(step);
        let step = look.turns_to(step, self.from.filter(|_| !app.is_still()));
        let corner = look.corner(style::SHEET);
        let sheet_wide = sheet[0];
        let sheet = rune::col()
            .size(sheet[0], sheet[1])
            .radius(corner)
            .clip_rounded(corner)
            .fill(look.colors.sheet)
            .child(step)
            .children((!is_first).then(|| self.foot(look, sheet_wide, is_wide)));
        rune::col()
            .key("tour")
            .role("dialog")
            .label(format!(
                "Welcome tour. Step {} of {}: {}",
                self.step.at() + 1,
                Step::ALL.len(),
                self.step.name()
            ))
            .pin(Some(0.0), Some(0.0), None, None)
            .size(wide, high)
            .fill(look.colors.desk)
            .modal_tx(false, Self::close)
            .child(self.bar(app, cx, is_wide))
            .child(in_the_middle(sheet))
    }

    fn is_page(&self, _: &Look) -> bool {
        true
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        // Escape ends only what is shown by itself, wherever the keyboard is.
        if event.key == Key::Escape && self.practice.is_shown() {
            return News::when(self.practice.begin());
        }
        if tx.focus_within(PLAY) {
            return News::when(self.practice.key(app, event, tx));
        }
        // A choice on the step has keys of its own.
        if tx.focus_within(CHOICES) {
            return News::None;
        }
        match event.key {
            Key::Right | Key::PageDown => self.turn(true, app, tx),
            Key::Left | Key::PageUp => self.turn(false, app, tx),
            _ => News::None,
        }
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let (still, clock) = (app.is_still(), tx.clock());
        if self.step == Step::Try {
            let went = self.practice.go_on(still, clock);
            if let Some(due) = self.practice.next() {
                tx.wake_at_key(ACTS, due);
            }
            return News::when(went);
        }
        let film = self.shown(app);
        let mut went = !self.film.shows(film);
        if went {
            self.film = Player::new(film);
        }
        let hidden = self.step == Step::Behave && app.settings.show_hidden;
        if self.film.now.hidden != hidden {
            self.film.now.show_hidden(hidden);
            went = true;
        }
        went |= self.film.go_on(still, clock);
        if let Some(due) = self.film.due() {
            tx.wake_at_key(ACTS, due);
        }
        News::when(went)
    }
}
