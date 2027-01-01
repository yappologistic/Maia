//! What's New: a page with what this version brought, and the ones before it a press away.

use maia_config::Command;
use maia_ui::{Button, Kind, Look, dot, hairline, icons, line, style, words};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx, WakeKey};

use super::films::Player;
use super::news::{First, Go, Group, Line, Picture, VERSIONS, Version};
use super::parts;
use super::tour::{in_the_middle, sheet_in};
use crate::app::App;
use crate::chrome;
use crate::dialog::{Dialog, News};
use crate::options::{Options, Part};

/// The button that closes it.
pub(super) const DONE: &str = "news/done";
const SCROLLS: &str = "news/scrolls";
const VERSIONS_KEY: &str = "news/versions";
const ACTS: WakeKey = WakeKey::new(6);

/// From here on the versions stand beside what is told of one.
const WIDE: f32 = 760.0;
const SIDE: f32 = 176.0;
const FOOT: f32 = 60.0;
/// The least width of a picture beside others, and of a group.
const CARD: f32 = 210.0;
const COLUMN: f32 = 300.0;
const GAP: f32 = 20.0;
/// From this width on the words stand beside a picture that is alone in its line.
const SPLIT: f32 = 460.0;
/// Around the words that lead somewhere.
const LINK: f32 = 6.0;
/// The height of a picture.
const PICTURE: f32 = 168.0;

/// The page, open.
pub struct WhatsNew {
    at: usize,
    /// What plays for each of the things that stand out.
    films: Vec<Option<Player>>,
}

impl WhatsNew {
    /// The newest version there is something to tell of.
    pub fn new() -> Self {
        Self::at(0)
    }

    /// The version `at`, counted from the newest.
    pub fn at(at: usize) -> Self {
        let first = VERSIONS.get(at).map_or(&[][..], |it| it.first);
        let film = |one: &First| match one.picture {
            Picture::Film(film) if one.on.is_here() => Some(Player::new(film)),
            _ => None,
        };
        Self {
            at,
            films: first.iter().map(film).collect(),
        }
    }

    fn turn_to(&mut self, at: usize, tx: &mut Tx) -> News {
        *self = Self::at(at.min(VERSIONS.len() - 1));
        tx.scroll_to_instant(SCROLLS, 0.0, 0.0);
        News::Some
    }

    /// The versions there are, one under the other or in a row.
    fn versions(&self, look: &Look, beside: bool) -> El {
        let c = &look.colors;
        let all = VERSIONS.iter().enumerate().map(|(at, version)| {
            let is_at = at == self.at;
            let number = line(
                version.number,
                look.label(),
                if is_at { c.ink } else { c.quiet },
            );
            let tab = rune::row()
                .key(format!("news/version/{at}"))
                .items_center()
                .role("tab")
                .label(format!("Version {}, {}", version.number, version.date))
                .a11y_selected(is_at)
                .focus_selected(is_at)
                .radius(look.corner(style::CONTROL));
            let tab = if beside {
                let (date, _) = version.date.rsplit_once(' ').unwrap_or_default();
                tab.w_full()
                    .h(style::HIGH)
                    .px(10.0)
                    .gap(8.0)
                    .child(number.grow(1.0))
                    .child(line(date, style::META, c.quiet))
            } else {
                tab.h(28.0).px(8.0).child(number)
            };
            look.answers(tab, is_at.then_some(look.chosen())).on_press(
                move |app: &mut App, tx: &mut Tx| {
                    app.in_dialog(|it: &mut Self, _| it.turn_to(at, tx));
                },
            )
        });
        let all = if beside {
            rune::col()
                .w(SIDE)
                .h_full()
                .py(28.0)
                .pl(16.0)
                .gap(2.0)
                .children(all)
        } else {
            rune::row()
                .w_full()
                .flex_wrap()
                .px(12.0)
                .pt(12.0)
                .gap(2.0)
                .children(all)
        };
        all.key(VERSIONS_KEY)
            .role("tablist")
            .label("Versions")
            .focus_group()
    }

    /// What stands out, side by side or one under the other.
    fn first(&self, app: &App, version: &Version, room: f32) -> Option<El> {
        let here = version.first.iter().zip(&self.films).enumerate();
        let here: Vec<_> = here.filter(|(_, (one, _))| one.on.is_here()).collect();
        if here.is_empty() {
            return None;
        }
        let fits = room >= (CARD + GAP) * here.len() as f32 - GAP;
        let shape = match here.len() {
            many if many > 1 && fits => Shape::Beside((room + GAP) / many as f32 - GAP),
            _ if room >= SPLIT => Shape::Row(room),
            _ => Shape::Under(room),
        };
        let cards = here
            .into_iter()
            .map(|(at, (one, film))| card(app, at, one, film.as_ref(), shape));
        let all = match shape {
            Shape::Beside(_) => rune::row().justify_between(),
            _ => rune::col().gap(GAP),
        };
        Some(all.w_full().children(cards))
    }
}

/// How something that stands out is laid out, and how wide it is.
#[derive(Clone, Copy)]
enum Shape {
    /// One of several beside each other, the picture over the words.
    Beside(f32),
    /// The picture at the left of the words.
    Row(f32),
    /// As the first, over the whole width.
    Under(f32),
}

/// Something that stands out: a picture, and what it is.
fn card(app: &App, at: usize, one: &First, film: Option<&Player>, shape: Shape) -> El {
    let look = &app.look;
    let c = &look.colors;
    let corner = look.corner(style::MENU);
    let wide = match shape {
        Shape::Beside(wide) | Shape::Under(wide) => wide,
        Shape::Row(wide) => (wide * 0.44).min(320.0),
    }
    .floor();
    let picture = rune::col()
        .size(wide, PICTURE)
        .shrink_by(0.0)
        .center()
        .radius(corner)
        .clip_rounded(corner)
        .fill(parts::ground(look))
        .a11y_hidden()
        .child(match film {
            Some(film) => small(film, app, [wide - 36.0, PICTURE - 40.0]),
            None => picture(app, one.picture, wide),
        });
    let go = one.go.map(|go| {
        let button = try_it(look, format!("news/first/{at}/go"), one.name, go);
        button.mt(6.0)
    });
    let said = rune::col()
        .items_start()
        .child(words(one.name, style::SECTION, c.ink).role("heading"))
        .child(words(one.about, style::TEXT, c.quiet).mt(3.0))
        .children(go);
    let card = match shape {
        Shape::Row(_) => rune::row()
            .w_full()
            .gap(24.0)
            .items_center()
            .child(picture)
            .child(said.grow(1.0).shrink().min_w(0.0)),
        _ => rune::col()
            .w(wide)
            .gap(12.0)
            .child(picture)
            .child(said.w_full()),
    };
    card.key(format!("news/first/{at}"))
}

/// A film, drawn smaller than it is so that all of it fits into a card.
fn small(film: &Player, app: &App, room: [f32; 2]) -> El {
    const SHARE: f32 = 0.6;
    rune::el().size(room[0], room[1]).child(
        film.el(app, room.map(|long| long / SHARE), false)
            .scale(SHARE)
            .origin(0.0, 0.0),
    )
}

fn picture(app: &App, picture: Picture, wide: f32) -> El {
    let look = &app.look;
    let c = &look.colors;
    let inner = (wide - 40.0).min(300.0);
    match picture {
        Picture::Mark => parts::mark(app, 112.0),
        Picture::Sign(icon) => {
            let sign = rune::icon(icon, 32.0).color(c.accent_text);
            look.float(rune::row().size(76.0, 76.0).center().child(sign), 18.0)
        }
        Picture::Faster(times, share) => {
            let bar = |number: &'static str, time: &'static str, share: f32, ink| {
                rune::col()
                    .w_full()
                    .gap(5.0)
                    .child(
                        rune::row()
                            .w_full()
                            .child(line(number, style::LABEL, c.ink).grow(1.0))
                            .child(line(time, style::META, c.quiet)),
                    )
                    .child(
                        rune::el()
                            .w(inner * share)
                            .h(10.0)
                            .radius(look.corner(5.0))
                            .fill(ink),
                    )
            };
            let [before, now] = times;
            rune::col()
                .w(inner)
                .gap(18.0)
                .child(bar("Before", before, 1.0, c.faint))
                .child(bar("Now", now, share, c.accent))
        }
        Picture::Files([bad, good]) => {
            let file = |[name, words]: [&'static str; 2], ink| {
                let said = rune::col()
                    .grow(1.0)
                    .child(line(name, style::LABEL, c.ink))
                    .child(line(words, style::META, c.quiet));
                let row = rune::row()
                    .w(inner.min(220.0))
                    .h(46.0)
                    .pl(10.0)
                    .pr(14.0)
                    .gap(12.0)
                    .items_center()
                    .child(super::inside::picture(look, "beach.jpg", [36.0, 27.0]))
                    .child(said)
                    .child(dot(ink, 8.0));
                look.float(row, style::MENU)
            };
            rune::col()
                .gap(12.0)
                .child(file(bad, c.danger))
                .child(file(good, c.good))
        }
        Picture::Newer => {
            let button = rune::row()
                .h(26.0)
                .px(10.0)
                .center()
                .radius(look.corner(style::CONTROL))
                .fill(c.accent)
                .child(line("Update", style::LABEL, c.on_accent));
            let row = rune::row()
                .h(42.0)
                .pl(12.0)
                .pr(8.0)
                .gap(10.0)
                .items_center()
                .child(line("A newer Maia is out", style::TEXT, c.ink))
                .child(button);
            look.float(row, style::MENU)
        }
        Picture::Film(_) => rune::el(),
    }
}

fn group(look: &Look, number: usize, group: &Group, wide: f32) -> Option<El> {
    let c = &look.colors;
    let here = group.lines.iter().enumerate();
    let here = here.filter(|(_, line)| line.on.is_here());
    let lines: Vec<El> = here
        .map(|(at, it): (usize, &Line)| {
            let go = it
                .go
                .map(|go| try_it(look, format!("news/{number}/{at}/go"), it.words, go));
            let said = rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_start()
                .gap(2.0)
                .child(words(it.words, style::TEXT, c.ink))
                .children(go);
            rune::row()
                .w_full()
                .gap(12.0)
                .role("listitem")
                .child(rune::icon(it.icon, 16.0).color(c.accent_text).mt(1.0))
                .child(said)
        })
        .collect();
    (!lines.is_empty()).then(|| {
        rune::col()
            .w(wide)
            .gap(12.0)
            .role("list")
            .label(group.name)
            .child(parts::part(look, group.name))
            .children(lines)
    })
}

/// The button that leads to what is told of.
fn try_it(look: &Look, key: String, what: &str, go: Go) -> El {
    let does = match go {
        Go::Option(_) | Go::Run(Command::Options) => "Open Options",
        Go::Run(Command::Computer) => "Open Computer",
        Go::Run(Command::CheckUpdates) => "Check for Updates",
        Go::Run(_) => "Try It",
    };
    let link = rune::row()
        .key(key)
        .h(24.0)
        .px(LINK)
        .ml(-LINK)
        .gap(5.0)
        .items_center()
        .radius(look.corner(style::TINY))
        .role("button")
        .label(format!("{does}: {what}"));
    look.answers(link, None)
        .child(line(does, look.label(), look.colors.accent_text))
        .child(rune::icon(&icons::ARROW_RIGHT, 12.0).color(look.colors.accent_text))
        .on_press(move |app: &mut App, tx: &mut Tx| match go {
            Go::Option(name) => {
                // It comes back to the page.
                let options = Options::finding(app, name);
                app.show_over(options);
            }
            Go::Run(command) => {
                app.close_dialog();
                app.run(command, tx);
            }
        })
}

impl Dialog for WhatsNew {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let Some(version) = VERSIONS.get(self.at) else {
            return rune::el();
        };
        let (wide, high) = cx.window_size();
        let [leading, trailing, bar_high] = chrome::page_bar(app, cx);
        let is_wide = wide >= WIDE;
        let sheet = sheet_in(look, wide, high);
        let side = if is_wide { SIDE } else { 0.0 };
        let pad = if is_wide { 40.0 } else { 16.0 };
        let room = sheet[0] - side - 2.0 * pad;
        let many = version.groups.iter();
        let many = many.filter(|it| it.lines.iter().any(|line| line.on.is_here()));
        let fit = (((room + 32.0) / (COLUMN + 32.0)) as usize).clamp(1, many.count().clamp(1, 2));
        let column = ((room + 32.0) / fit as f32 - 32.0).floor();
        let groups = version.groups.iter().enumerate();
        let groups = groups.filter_map(|(at, it)| group(look, at, it, column));
        let title = if is_wide { style::HERO } else { style::LARGE };
        let head = rune::col()
            .w_full()
            .child(words(format!("Maia {}", version.number), title, c.ink).role("heading"))
            .child(line(version.date, style::TEXT, c.quiet).mt(4.0))
            .child(words(version.words, style::READ, c.ink).mt(12.0));
        let told = rune::col()
            .key(format!("news/at/{}", self.at))
            .w(room)
            .gap(28.0)
            .child(head)
            .children(self.first(app, version, room))
            .child(rune::row().w_full().flex_wrap().gap(32.0).children(groups));
        let told = rune::row()
            .w_full()
            .shrink_by(0.0)
            .justify_center()
            .px(pad)
            .pt(if is_wide { 32.0 } else { 16.0 })
            .pb(32.0)
            .child(told);
        let told = rune::col()
            .key(SCROLLS)
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            // In a small window they would leave no room for what is told.
            .children((!is_wide).then(|| self.versions(look, false).shrink_by(0.0)))
            .child(told);
        let body = if is_wide {
            rune::row()
                .child(self.versions(look, true))
                .child(told.h_full())
        } else {
            rune::col().child(told.w_full())
        };
        let corner = look.corner(style::SHEET);
        let sheet = rune::col()
            .size(sheet[0], sheet[1])
            .radius(corner)
            .clip_rounded(corner)
            .fill(c.sheet)
            .child(body.w_full().h(sheet[1] - FOOT - look.hair()))
            .child(hairline(look))
            .child(foot(look, wide, pad));
        let bar = rune::row()
            .w_full()
            .h(bar_high)
            .pl(leading + 16.0)
            .pr(trailing + style::GAP)
            .items_center()
            .window_drag()
            .gap(8.0)
            .child(rune::icon(&icons::GIFT, 15.0).color(c.quiet))
            .child(line("What’s New", look.label(), c.ink));
        rune::col()
            .key("news")
            .role("dialog")
            .label(format!("What’s new in Maia {}", version.number))
            .pin(Some(0.0), Some(0.0), None, None)
            .size(wide, high)
            .fill(c.desk)
            .modal_tx(false, |app: &mut App, _: &mut Tx| app.close_dialog())
            .child(bar)
            .child(in_the_middle(sheet))
    }

    fn is_page(&self, _: &Look) -> bool {
        true
    }

    fn key(&mut self, _: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if tx.focus_within(VERSIONS_KEY) {
            return News::None;
        }
        match event.key {
            Key::Right => self.turn_to(self.at + 1, tx),
            Key::Left => self.turn_to(self.at.saturating_sub(1), tx),
            _ => News::None,
        }
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let (still, clock) = (app.is_still(), tx.clock());
        let mut went = false;
        for film in self.films.iter_mut().flatten() {
            went |= film.go_on(still, clock);
        }
        let due = self.films.iter().flatten().filter_map(Player::due);
        if let Some(due) = due.reduce(f64::min) {
            tx.wake_at_key(ACTS, due);
        }
        News::when(went)
    }
}

fn foot(look: &Look, wide: f32, pad: f32) -> El {
    let leads = |key: &'static str, name: &'static str| Button::new(look, key, name);
    let tour = leads("news/tour", "Take the Tour")
        .on_press(|app: &mut App, tx: &mut Tx| {
            app.close_dialog();
            app.run(Command::Welcome, tx);
        })
        .el();
    let name = if wide < 480.0 {
        "All Keys"
    } else {
        "Keys of All Commands"
    };
    let keys = leads("news/keys", name)
        .on_press(|app: &mut App, _: &mut Tx| {
            let keys = Options::new(app, Part::Keys);
            app.show_over(keys);
        })
        .el();
    let done = Button::new(look, DONE, "Done")
        .kind(Kind::Main)
        .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
        .el();
    rune::row()
        .w_full()
        .h(FOOT)
        .pl(16.0)
        .pr(pad)
        .gap(8.0)
        .items_center()
        // What only leads on makes way for what closes it.
        .children((wide >= 280.0).then_some(tour))
        .children((wide >= 380.0).then_some(keys))
        .child(rune::spacer())
        .child(done)
}
