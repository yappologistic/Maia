//! Quick Look, as Finder has it: the file at the keyboard, large over the window. It asks for
//! nothing. The arrows go on in the list below it and it shows what they come to, and the same key
//! or Escape closes it.

use std::cell::Cell;

use maia_base::say;
use maia_base::time::Room;
use maia_ui::{Look, icons, line, spinner, style};
use rune::{El, Icon, TextStyle, Tx, WheelEvent};

use super::contents::Contents;
use super::frame::enlarging;
use super::picture::Picture;
use super::show::{Place, Show};
use super::sign::Sign;
use super::turn::Now;
use crate::app::App;
use crate::panels::Id;

/// The bar over what is shown, and what is around that at the other sides.
const BAR: f32 = 38.0;
const AROUND: f32 = 5.0;
/// The corners of the panel.
const CORNER: f32 = 16.0;
/// What stays free of the window around it at the least.
const FREE: f32 = 16.0;
/// The same at the top, where macOS draws the buttons of the window over all that Maia shows.
const TOP: f32 = 42.0;
/// How large it is for what has no size of its own, for what is only said, and at the least.
const USUAL: [f32; 2] = [816.0, 723.0];
const CARD: [f32; 2] = [574.0, 327.0];
const LEAST: [f32; 2] = [320.0, 160.0];
/// The round buttons at its start: how large they are, what of them can be pressed, and how far the
/// first is from the edge.
const ROUND: f32 = 12.0;
const HIT: [f32; 2] = [20.0, 24.0];
const START: f32 = 8.0;
/// The button at its end.
const OPENS: f32 = 24.0;
/// The name on a card, and the sign before it.
const NAME: TextStyle = TextStyle::new(20.0, 600.0).lh(26.0);
const SIGN: f32 = 256.0;

/// What is known of it while it is open.
#[derive(Debug)]
pub(super) struct Quick {
    /// It fills the window.
    whole: bool,
    /// How large it was drawn last, for as long as the next file is read.
    last: Cell<[f32; 2]>,
}

/// The size of the panel for what is `own` points large by itself, in a window of `window`: as it
/// is, or as much smaller as it has to be.
fn size_for(own: Option<[f32; 2]>, [wide, high]: [f32; 2], window: [f32; 2]) -> [f32; 2] {
    let most = window.map(|side| (side - 2.0 * FREE).max(1.0));
    let Some(own) = own else {
        return [wide.min(most[0]), high.min(most[1])];
    };
    let edges = [2.0 * AROUND, BAR + AROUND];
    let room = [most[0] - edges[0], most[1] - edges[1]].map(|side| side.max(1.0));
    let scale = (room[0] / own[0]).min(room[1] / own[1]).min(1.0);
    let side = |own: f32, edges: f32, least: f32, most: f32| {
        let side = (own * scale + edges).round();
        side.max(least).min(most)
    };
    [
        side(own[0], edges[0], LEAST[0], most[0]),
        side(own[1], edges[1], LEAST[1], most[1]),
    ]
}

/// Whether there is nothing to see of it but what it is called: a folder, and what has no preview.
fn is_card(now: &Now, show: &dyn Show) -> bool {
    now.subject.folder || show.as_a::<Sign>().is_some()
}

/// A round button at the start of the bar.
fn round(look: &Look, key: &str, icon: &'static Icon, name: &str) -> El {
    let c = &look.colors;
    let ground = maia_theme::between(c.raised, c.ink, 0.6);
    let light = rune::row()
        .size(ROUND, ROUND)
        .center()
        .radius(ROUND / 2.0)
        .fill(ground)
        .child(rune::icon(icon, 9.0).color(c.raised));
    let button = rune::row()
        .key(format!("quick/{key}"))
        .size(HIT[0], HIT[1])
        .center()
        .radius(look.corner(ROUND))
        .role("button")
        .label(name.to_owned())
        .child(light);
    look.answers(look.told(button, name, &[]), None)
}

impl App {
    /// Whether the preview of the panel `id` is over the window now.
    pub(super) fn is_quick(&self, id: Id) -> bool {
        self.inspect.quick.is_some() && self.panels.active() == id
    }

    /// Opens Quick Look or closes it.
    pub(crate) fn quick_look(&mut self) {
        let id = self.panels.active();
        if self.inspect.quick.take().is_some() {
            return;
        }
        self.inspect.quick = Some(Quick {
            whole: false,
            last: Cell::new(USUAL),
        });
        // What there is to see is another question while it is open.
        if self.subject_of(id).is_none() {
            self.inspect.quick = None;
            return;
        }
        self.inspect.focus = None;
    }

    /// Closes it. False when it was not open.
    pub(crate) fn close_quick_look(&mut self) -> bool {
        self.inspect.quick.take().is_some()
    }

    /// Closes it when something else is over the list, or there is nothing left to look at.
    pub(super) fn heed_quick(&mut self) -> bool {
        let is_over = self.over.dialog.is_some()
            || self.is_viewing()
            || self.underway.rename.is_some()
            || self.tab().hides_list()
            || self.subject_of(self.panels.active()).is_none();
        is_over && self.close_quick_look()
    }

    /// What is over the window while it is open, which is `window` points large.
    pub(crate) fn quick_panel(&self, window: [f32; 2]) -> Option<El> {
        let quick = self.inspect.quick.as_ref()?;
        let id = self.panels.active();
        let inspector = self.inspect.of(id)?;
        let is_late = inspector.coming.as_ref().is_some_and(|it| it.is_late);
        let now = inspector.now.as_ref().filter(|_| !is_late);
        let shown = now.and_then(|now| Some((now, now.show.as_deref()?)));
        let top = TOP + self.ground.covered();
        let window = [window[0], (window[1] - top + FREE).max(1.0)];
        let size = match shown {
            _ if quick.whole => window.map(|side| (side - 2.0 * FREE).max(1.0)),
            Some((now, show)) if is_card(now, show) => size_for(None, CARD, window),
            Some((_, show)) => {
                let picture = show.as_a::<Picture>();
                let own = picture.and_then(Picture::own_size);
                // How large a picture is shows once it was drawn. Until then the panel stays as it is.
                let is_known = picture.is_none() || own.is_some();
                let usual = if is_known { USUAL } else { quick.last.get() };
                size_for(own, usual, window)
            }
            None => size_for(None, quick.last.get(), window),
        };
        quick.last.set(size);
        let look = self.look.on_glass();
        let room = [size[0] - 2.0 * AROUND, size[1] - BAR - AROUND].map(|side| side.max(1.0));
        let inside = match shown {
            Some((now, show)) if is_card(now, show) => self.quick_card(&look, id, now, room),
            Some((now, show)) => {
                let at = Place {
                    panel: id,
                    serial: now.serial,
                    size: room,
                };
                let corner = look.within(CORNER, AROUND);
                enlarging(show, self, at)
                    .fill(self.look.colors.sheet)
                    .radius(corner)
                    .clip_rounded(corner)
            }
            None => rune::col()
                .size(room[0], room[1])
                .center()
                .children(is_late.then(|| spinner(&look, 20.0, look.colors.quiet))),
        };
        let name = match (is_late, now) {
            (true, _) => inspector.coming.as_ref().map(|coming| &coming.subject),
            (false, now) => now.map(|now| &now.subject),
        };
        let name = name.map_or_else(String::new, |subject| {
            maia_base::names::shown(&subject.name)
        });
        let is_named = shown.is_none_or(|(now, show)| !is_card(now, show));
        let panel = rune::col()
            .key("quick")
            .role("region")
            .label(format!("Quick Look: {name}"))
            .pin(
                Some(((window[0] - size[0]) / 2.0).round()),
                Some((top + (window[1] - FREE * 2.0 - size[1]) / 2.0).round()),
                None,
                None,
            )
            .size(size[0], size[1])
            // Nothing below it hears of a press or the wheel.
            .preserve_focus_on_press(true)
            .focusable(false)
            .on_press(|_: &mut Self, _: &mut Tx| {})
            .on_wheel(|_: &mut Self, _: WheelEvent, _: &mut Tx| true)
            .child(
                Self::quick_bar(&look, quick.whole, is_named.then_some(name), now)
                    .instant_changes(),
            )
            .child(rune::row().px(AROUND).child(inside).instant_changes());
        Some(self.look.looks(self.look.floats(panel, CORNER)))
    }

    fn quick_bar(look: &Look, is_whole: bool, name: Option<String>, now: Option<&Now>) -> El {
        let c = &look.colors;
        let close =
            round(look, "close", &icons::X, "Close").on_press(|app: &mut Self, _: &mut Tx| {
                app.close_quick_look();
            });
        let (icon, words) = if is_whole {
            (&icons::MINIMIZE_2, "Make Smaller")
        } else {
            (&icons::MAXIMIZE_2, "Fill the Window")
        };
        let fill = round(look, "fill", icon, words).on_press(|app: &mut Self, _: &mut Tx| {
            if let Some(quick) = &mut app.inspect.quick {
                quick.whole = !quick.whole;
            }
        });
        let opens = now.filter(|now| now.subject.real && !now.subject.folder);
        let opens = opens.map(|now| {
            let words = match &now.opens_with {
                Some(program) => format!("Open with {program}"),
                None => "Open".to_owned(),
            };
            let path = now.subject.path.clone();
            let button = rune::row()
                .key("quick/open")
                .h(OPENS)
                .px(12.0)
                .items_center()
                .radius(look.corner(OPENS / 2.0))
                .role("button")
                .child(line(words, style::TEXT, c.ink));
            look.answers(button, Some(c.ink.alpha(0.1))).on_press(
                move |app: &mut Self, tx: &mut Tx| {
                    app.close_quick_look();
                    // What was shown, whatever is chosen with it.
                    let id = app.panels.active();
                    if let Some(item) = app.tab().listing.find([path.as_path()]).first().copied() {
                        app.item_activated(id, item, tx);
                    }
                },
            )
        });
        rune::row()
            .w_full()
            .h(BAR)
            .pl(START)
            .pr(START)
            .items_center()
            .child(close)
            .child(fill)
            .child(
                rune::row()
                    .grow(1.0)
                    .min_w(0.0)
                    .shrink()
                    .pl(4.0)
                    .pr(12.0)
                    .children(name.map(|name| {
                        line(name, style::SECTION, c.ink)
                            .truncate_middle()
                            .min_w(0.0)
                            .shrink()
                    })),
            )
            .children(opens)
    }

    /// What is said of a folder, or of a file that has no preview.
    fn quick_card(&self, look: &Look, id: Id, now: &Now, room: [f32; 2]) -> El {
        let c = &look.colors;
        let subject = &now.subject;
        let side = SIGN.min(room[0] * 0.45).min(room[1] - 16.0).max(32.0);
        let sign = self.tab_of(id).and_then(|tab| {
            let at = tab.choice.cursor.or_else(|| tab.in_front())?;
            let item = tab.item(at)?;
            let is_it = tab.path_of(at).is_some_and(|path| path == subject.path);
            is_it.then(|| super::signs::sign_apart(self, tab, at, &item, side))
        });
        let sign = sign.unwrap_or_else(|| subject.sign(self, side));
        let total = || Some(self.engines.totals.get(&subject.path)?.size);
        let size = if subject.folder {
            total()
        } else {
            subject.size
        };
        let size = size
            .filter(|_| subject.special.is_none())
            .map(|size| self.sized(size));
        let show = now.show.as_deref();
        let count = show
            .and_then(|show| show.as_a::<Contents>())
            .map(Contents::count);
        let about = match count {
            Some(count) => {
                let count = say::count(count, "item", "items");
                size.map_or(count.clone(), |size| format!("{size}, {count}"))
            }
            None => size.map_or(subject.what.clone(), |size| {
                format!("{} - {size}", subject.what)
            }),
        };
        let changed = subject.modified.map(|at| {
            let at = self.dated(at.div_euclid(1_000_000_000), Room::Wide);
            format!("Last modified {at}")
        });
        let why = show
            .and_then(|show| show.as_a::<Sign>())
            .and_then(Sign::why);
        let says = |words: String| line(words, style::TEXT, c.quiet).truncate();
        let name = maia_base::names::shown(&subject.name);
        rune::row()
            .size(room[0], room[1])
            .pl(18.0)
            .pr(12.0)
            .pb(16.0)
            .gap(20.0)
            .items_center()
            .child(sign.a11y_hidden())
            .child(
                rune::col()
                    .grow(1.0)
                    .min_w(0.0)
                    .shrink()
                    .gap(4.0)
                    .child(line(name, NAME, c.ink).truncate_middle().role("heading"))
                    .child(says(about))
                    .children(changed.map(says))
                    .children(why.map(|why| {
                        maia_ui::words(why.to_owned(), style::TEXT, c.quiet).max_lines(4)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture is never cut, never drawn larger than it is, and keeps its shape; the panel
    /// around it is never larger than the window.
    #[test]
    fn a_picture_is_as_large_as_it_is_or_as_the_window_lets_it() {
        maia_testkit::cases(2_000, |dice| {
            let side = |dice: &mut maia_testkit::Dice, most: usize| (1 + dice.below(most)) as f32;
            let own = [side(dice, 9_000), side(dice, 9_000)];
            let window = [320.0 + side(dice, 3_000), 240.0 + side(dice, 2_000)];
            let size = size_for(Some(own), USUAL, window);
            assert!(size[0] <= window[0] - 2.0 * FREE && size[1] <= window[1] - 2.0 * FREE);
            let room = [size[0] - 2.0 * AROUND, size[1] - BAR - AROUND];
            let scale = (room[0] / own[0]).min(room[1] / own[1]);
            // At most one side has more room than it takes, or both where the bar needs it.
            let drawn = own.map(|side| side * scale.min(1.0));
            let is_tight = (0..2).any(|at| (drawn[at] - room[at]).abs() <= 1.0);
            let is_least = size[0] <= LEAST[0] && size[1] <= LEAST[1];
            assert!(is_tight || is_least, "{own:?} in {window:?}: {size:?}");
        });
        assert_eq!(
            size_for(Some([640.0, 420.0]), USUAL, [1440.0, 900.0]),
            [650.0, 463.0]
        );
        assert_eq!(size_for(None, USUAL, [1000.0, 700.0]), [816.0, 668.0]);
    }
}
