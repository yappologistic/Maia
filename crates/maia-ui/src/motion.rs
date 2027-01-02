//! What glides when "Smooth animations" is on: how far, for how long and along which curve.
//!
//! All times and curves are here, and nothing else moves by itself. Each function gives back its
//! element as it was where [`Look::smooth`] is off. The window as a whole changes at once
//! (`instant_changes`); what glides says so with `animated_changes`, and what is in it is told
//! to change at once again. So a thing moves as one, and nothing moves that was not meant to.
//!
//! What a person does never waits for any of it. Rune takes what is leaving out of the way of the
//! pointer and the keyboard when it is told to go, and only draws it a little longer. The times
//! are those that Windows gives: 83 ms to fade, 167 ms to open, 250 ms for what crosses the window.
//!
//! In the manner of Windows the times, sizes and curves are those that its own controls have, as they
//! are written in its open source.
//!
//! In the manner of macOS much less moves. What is chosen in a sidebar, a list or a menu, what a folder
//! shows, and the ground under the pointer change from one frame to the next, and a menu is there at
//! once. What does move has the times and curves that were measured on films of macOS 26.

use std::cell::RefCell;

use rune::{Anim, Beat, Curve, Easing, Edge, El, LoopSpec, Sequence, Spring, Transition, Vec2};

use crate::look::Look;
use crate::shape::BAR;

/// Seconds for a change of colour, such as the ground under the pointer.
pub(crate) const FADES: f32 = 0.083;
/// Seconds for something that opens.
const OPENS: f32 = 0.167;
/// Seconds for something that closes. Nobody waits for it, so it is quicker.
const CLOSES: f32 = 0.1;
/// Seconds for something that stays and has another place now.
pub(crate) const MOVES: f32 = 0.25;

/// Seconds that a menu of macOS fades for, which was measured as all below were: it is pale at once
/// and gone slowly.
const FADES_AWAY: f32 = 0.22;
const PALER: Easing = Easing::cubic(0.25, 0.1, 0.25, 1.0);
/// The spring that an alert comes with: it is a little too large for a moment. Then how long it takes
/// to be solid, and to go.
const POPS: Spring = Spring::new(0.27, 0.48);
const SOLID: f32 = 0.12;
const SHUTS: f32 = 0.26;
/// How a sheet with parts of its own comes: down to its place, over so many points.
const UNROLLS: f32 = 0.31;
const ROLL: f32 = 32.0;
/// The period of the spring for tabs that make room for each other.
const TABS: f32 = 0.32;
/// How long a knob takes to its other place.
const KNOB: f32 = 0.2;
/// The sidebar and the other large parts of a window.
const PARTS: f32 = 0.22;
/// What lies over the window behind an alert or a sheet.
const SHADES: f32 = 0.24;
const PARTED: Easing = Easing::cubic(0.42, 0.0, 0.58, 1.0);

/// In the manner of Windows a dialog is a little larger than it will be when it comes, and again when it
/// goes, and a menu slides out from under the edge it hangs on, of which half is there at once.
const LARGER: f32 = 1.05;
const SLIDES_OUT: Easing = Easing::Piecewise(&HALF_WAY);
/// The bar at the chosen place reaches out to the next one, and then its other end follows.
const REACHES: Curve = Curve::tween(0.2, Easing::cubic(0.9, 0.1, 1.0, 0.2));
const FOLLOWS: Curve = Curve::tween(0.4, Easing::cubic(0.1, 0.9, 0.2, 1.0));
const THEN: f32 = 0.2;
/// The knob of a switch goes to its other side, and the sign in a box is drawn and wiped away.
const SWITCHES: Curve = Curve::tween(0.367, Easing::cubic(0.1, 0.9, 0.2, 1.0));
const TICKS: Curve = Curve::tween(0.317, Easing::cubic(0.55, 0.0, 0.0, 1.0));
const WIPES: Curve = Curve::tween(0.067, Easing::LINEAR);
/// More than it ever reaches out.
const LONG: f32 = 2000.0;

/// Around a menu, all that its shadow takes, and above it, where the line around it is.
const SHADE: f32 = 32.0;
const LINE: f32 = 3.0;

/// Something comes: fast at first, and slowly into its place.
const ARRIVES: Easing = Easing::cubic(0.0, 0.0, 0.0, 1.0);
/// Something goes to another place: it sets out at once, and slowly comes to rest.
const GOES: Easing = Easing::cubic(0.55, 0.55, 0.0, 1.0);

/// [`ARRIVES`] from the half on. The curve is `x = t³`, `y = 3t² - 2t³`.
const HALF_WAY: [[f32; 2]; 33] = {
    let mut all = [[0.0; 2]; 33];
    let (mut left, mut at): (&mut [_], f32) = (&mut all, 0.0);
    while let Some((point, rest)) = left.split_first_mut() {
        let t = at / 32.0;
        *point = [t * t * t, 0.5 + 0.5 * t * t * (3.0 - 2.0 * t)];
        (left, at) = (rest, at + 1.0);
    }
    all
};

/// Points that a menu comes from the side it hangs on.
const DROP: f32 = 10.0;
/// The size a dialog begins with, as a share of its own.
const SMALL: f32 = 0.96;
/// The same in the manner of macOS.
const SMALLER: f32 = 0.9;
/// How strong what a folder shows is at once. It can be read from the first frame on.
const SEEN: f32 = 0.5;
/// Points that it comes from.
const STEP: f32 = 18.0;

/// Seconds for a page of the tour, which comes from further, and for the check at what is done
/// there.
const TURNS: f32 = 0.25;
const DRAWS: f32 = 0.3;
/// Points that a page comes from.
const LEAF: f32 = 36.0;

/// Where something comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whence {
    /// Its left side.
    Left,
    /// Its right side.
    Right,
    /// Over it.
    Above,
    /// Under it.
    Below,
}

impl Whence {
    /// So many points to that side.
    fn points(self, far: f32) -> [f32; 2] {
        match self {
            Self::Left => [-far, 0.0],
            Self::Right => [far, 0.0],
            Self::Above => [0.0, -far],
            Self::Below => [0.0, far],
        }
    }
}

/// A spring that comes to rest without going too far.
fn spring(period: f32) -> Curve {
    Curve::from(Spring::new(period, 0.0))
}

fn fading() -> Curve {
    Curve::tween(FADES, Easing::LINEAR)
}

/// The same place in two lists of steps, for one to follow the other: Rune plays a list again when
/// it is told another one.
macro_rules! comes_from {
    ($x:expr, $y:expr) => {
        [
            &[
                Beat::new(0.0).opacity(SEEN).translate($x, $y),
                Beat::new(OPENS as f64).easing(ARRIVES),
            ],
            &[
                Beat::new(0.0).opacity(SEEN).translate($x, $y),
                Beat::new(OPENS as f64).easing(ARRIVES),
                Beat::new(OPENS as f64 + 0.001),
            ],
        ]
    };
}

const TURNED: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(LEAF, 0.0),
    Beat::new(TURNS as f64).easing(ARRIVES),
];
const TURNED_BACK: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(-LEAF, 0.0),
    Beat::new(TURNS as f64).easing(ARRIVES),
];

const FROM_LEFT: [&[Beat]; 2] = comes_from!(-STEP, 0.0);
const FROM_RIGHT: [&[Beat]; 2] = comes_from!(STEP, 0.0);
const FROM_ABOVE: [&[Beat]; 2] = comes_from!(0.0, -STEP);
const FROM_BELOW: [&[Beat]; 2] = comes_from!(0.0, STEP);

/// Which one of several rows is chosen and which was before, for the bar at it to go from one to the other.
/// The one who has the rows keeps it, and asks [`Look::bar_at`] for the bar of each.
#[derive(Debug, Default)]
pub struct Went(RefCell<Way>);

#[derive(Debug, Default)]
struct Way {
    now: Option<(String, f32)>,
    /// How far below the one before the chosen one is.
    before: Option<(String, f32)>,
}

impl Went {
    /// The chosen row is `key`, `at` points below the first one, or none is. To be told before the rows
    /// are drawn.
    pub fn to(&self, chosen: Option<(&str, f32)>) {
        let mut way = self.0.borrow_mut();
        let Some((key, at)) = chosen else {
            *way = Way::default();
            return;
        };
        match &mut way.now {
            Some((now, was)) if now == key => *was = at,
            now => {
                let before = now.replace((key.to_owned(), at));
                way.before = before.map(|(key, was)| (key, at - was));
            }
        }
    }

    /// How far the bar has to go to the row `key` if that is chosen, and from it if it was.
    fn way(&self, key: &str) -> Option<(bool, f32)> {
        let way = self.0.borrow();
        let is = |it: &Option<(String, f32)>| it.as_ref().is_some_and(|(it, _)| it == key);
        let far = way.before.as_ref().map_or(0.0, |(_, far)| *far);
        (is(&way.now) || is(&way.before)).then(|| (is(&way.now), far))
    }
}

/// `el`, a round part of a control of Windows that is as large as it is at rest, `over` times as large
/// while the pointer is at the control, and `held` times that, each way, while it is pressed. What is
/// `aside` of its middle grows that way.
pub(crate) fn swells(el: El, over: f32, held: [f32; 2], aside: f32, time: f32) -> El {
    let curve = Curve::tween(time, ARRIVES);
    let [wide, high] = held;
    let inner = el
        .origin(0.5 + aside, 0.5)
        .group_press_scale_xy(wide, high)
        .press_motion(curve, curve);
    rune::el()
        .group_scale(over)
        .group_motion(curve, curve)
        .child(inner)
}

impl Look {
    fn opening(&self) -> Curve {
        if self.is_mac() {
            Curve::tween(KNOB, PARTED)
        } else {
            Curve::tween(OPENS, ARRIVES)
        }
    }

    fn closing(&self) -> Curve {
        if self.is_mac() {
            Curve::tween(FADES_AWAY, PALER)
        } else {
            // What goes only fades in the manner of Windows, as fast as anything does there.
            let time = if self.is_windows() { FADES } else { CLOSES };
            Curve::tween(time, Easing::LINEAR)
        }
    }

    /// Large parts of the window go together, so all of them have the same.
    fn moving(&self) -> Curve {
        if self.is_mac() {
            Curve::tween(PARTS, PARTED)
        } else {
            Curve::tween(MOVES, GOES)
        }
    }

    /// The window, in which all changes at once but for what is given to the others here.
    pub fn window(&self, el: El) -> El {
        let ground = if self.smooth && !self.is_mac() {
            Anim::from(fading())
        } else {
            Anim::INSTANT
        };
        el.instant_changes()
            .motion(Spring::NONE)
            .hover_motion_within(ground, ground)
    }

    /// `el`, a menu that hangs somewhere and comes `from` there.
    pub fn drops(&self, el: El, from: Whence) -> El {
        if !self.smooth {
            return el;
        }
        if self.is_mac() {
            return self.goes(el).frame_motion(Anim::INSTANT);
        }
        if self.is_windows() {
            // What is in it slides out: see `slides_out`.
            return self.goes(el).frame_motion(Anim::INSTANT);
        }
        let [x, y] = from.points(DROP);
        let comes = Transition::offset(x, y).combined(Transition::opacity());
        el.animated_changes()
            .frame_motion(Anim::INSTANT)
            .transition(Transition::asymmetric(comes, Transition::opacity()))
            .transition_motion(self.opening(), self.closing())
            .transition_opacity_motion(fading(), self.closing())
    }

    /// `menu`, what is in something that [`drops`](Self::drops): in the manner of Windows it slides out from
    /// under its own upper edge, with its shadow, and elsewhere it stays as it is.
    pub fn slides_out(&self, menu: El) -> El {
        if !self.smooth || !self.is_windows() {
            return menu;
        }
        let mut slides = Transition::none();
        slides.insertion.offset_fraction = Vec2::new(0.0, -1.0);
        let at_once = |el: El, comes: Transition| {
            el.shrink()
                .min_h(0.0)
                .transition(comes)
                .transition_opacity_motion(Anim::INSTANT, Anim::INSTANT)
        };
        let menu = at_once(rune::col(), slides)
            .animated_changes()
            .frame_motion(Anim::INSTANT)
            .transition_motion(Curve::tween(MOVES, SLIDES_OUT), Anim::INSTANT)
            .child(menu.mount_whole());
        // The cut is at its upper edge alone, and there it leaves the line around it.
        let cut = at_once(rune::col(), Transition::none())
            .mt(-LINE)
            .pt(LINE)
            .mx(-SHADE)
            .px(SHADE)
            .mb(-SHADE)
            .pb(SHADE)
            .clip_soft(0.0)
            .child(menu);
        // Whoever puts it somewhere gives this one a margin, and not the one that needs its own.
        at_once(rune::col(), Transition::none()).child(cut)
    }

    /// `el`, which holds what closes with it: it fades when it goes, and comes at once.
    pub fn goes(&self, el: El) -> El {
        if !self.smooth {
            return el;
        }
        el.animated_changes()
            .transition(Transition::opacity())
            .transition_motion(Anim::INSTANT, self.closing())
    }

    /// `el`, what lies over the window behind a dialog.
    pub(crate) fn darkens(&self, el: El) -> El {
        if !self.smooth {
            return el;
        }
        let (comes, goes) = if self.is_mac() {
            let shades = Curve::tween(SHADES, Easing::LINEAR);
            (shades, shades)
        } else {
            (fading(), self.closing())
        };
        el.animated_changes()
            .transition(Transition::opacity())
            .transition_motion(comes, goes)
    }

    /// `el`, a sheet of macOS with parts of its own, which comes down to its place and goes back up.
    pub(crate) fn unrolls(&self, el: El) -> El {
        if !self.smooth {
            return el;
        }
        let whole = Transition::offset(0.0, -ROLL).combined(Transition::opacity());
        let shuts = Curve::tween(SHUTS, Easing::LINEAR);
        el.animated_changes()
            .frame_motion(Anim::INSTANT)
            .transition(whole)
            .transition_motion(spring(UNROLLS), Curve::tween(SHUTS, PARTED))
            .transition_opacity_motion(Curve::tween(SOLID, Easing::LINEAR), shuts)
    }

    /// `el`, a dialog, which grows a little as it comes.
    pub(crate) fn grows(&self, el: El) -> El {
        if !self.smooth {
            return el;
        }
        if self.is_mac() {
            let whole = Transition::scale(SMALLER).combined(Transition::opacity());
            let shuts = Curve::tween(SHUTS, Easing::LINEAR);
            return el
                .animated_changes()
                .frame_motion(Anim::INSTANT)
                .transition(whole)
                .transition_motion(Curve::from(POPS), shuts)
                .transition_opacity_motion(Curve::tween(SOLID, Easing::LINEAR), shuts);
        }
        if self.is_windows() {
            let whole = Transition::scale(LARGER).combined(Transition::opacity());
            let [comes, goes] = [MOVES, OPENS].map(|time| Curve::tween(time, ARRIVES));
            return el
                .animated_changes()
                .frame_motion(Anim::INSTANT)
                .transition(whole)
                .transition_motion(comes, goes)
                .transition_opacity_motion(fading(), fading());
        }
        let comes = Transition::scale(SMALL).combined(Transition::opacity());
        el.animated_changes()
            .frame_motion(Anim::INSTANT)
            .transition(Transition::asymmetric(comes, Transition::opacity()))
            .transition_motion(self.opening(), self.closing())
            .transition_opacity_motion(fading(), self.closing())
    }

    /// `el`, a panel over the window that shows one thing after the other: it comes as a dialog does,
    /// and goes on to the size that the next one has.
    pub fn looks(&self, el: El) -> El {
        if !self.smooth {
            return el;
        }
        self.grows(el).frame_motion(self.moving())
    }

    /// `el`, whose own place is another one now and then: it goes there. What is in it lies as it
    /// will at the end from the start.
    pub fn moves(&self, el: El) -> El {
        if !self.smooth {
            return el;
        }
        // One more of them is there at once, in the place that the others make for it.
        el.animated_changes()
            .frame_motion(self.moving())
            .transition(Transition::none())
    }

    /// The same for `el`, a part at the edge of the window that comes `from` there and goes back,
    /// `far` points.
    pub fn slides(&self, el: El, from: Whence, far: f32) -> El {
        if !self.smooth {
            return el;
        }
        let [x, y] = from.points(far);
        self.moves(el)
            .transition(Transition::offset(x, y).fade_last(0.01))
            .transition_motion(self.moving(), self.moving())
    }

    /// The bar at the row `key`, which is `high`, in the manner of Windows, where it is or was the chosen
    /// one. Its one end reaches out towards the next row as far as its own goes, and then the one there has
    /// its other end follow: between the rows nothing is seen.
    pub fn bar_at(&self, went: &Went, key: &str, high: f32) -> Option<El> {
        let (is_now, far) = went.way(key)?;
        if !self.smooth {
            return self.accent_bar().filter(|_| is_now);
        }
        if !self.is_windows() {
            return None;
        }
        let [wide, long] = BAR;
        let then = |curve: Curve| Anim {
            delay: THEN,
            ..Anim::new(curve)
        };
        let goes = if is_now {
            then(FOLLOWS)
        } else {
            REACHES.into()
        };
        let blink = then(Curve::tween(0.001, Easing::LINEAR));
        let end = |is_upper: bool| {
            // The end that comes last has come from the row before, and the one that is first goes on.
            let way = if is_upper { far.min(0.0) } else { far.max(0.0) };
            let whence = if is_upper {
                -far.max(0.0)
            } else {
                -far.min(0.0)
            };
            let edge = Some((high - long) / 2.0);
            let [above, below] = if is_upper { [edge, None] } else { [None, edge] };
            let strip = self
                .bar(long + LONG)
                .pin(Some(0.0), above, None, below)
                .offset(0.0, if is_now { 0.0 } else { way })
                .offset_motion(goes)
                .transition(Transition::asymmetric(
                    Transition::offset(0.0, whence),
                    Transition::none(),
                ))
                .transition_motion(then(FOLLOWS), Anim::INSTANT);
            let [above, below] = if is_upper {
                [Some(0.0), None]
            } else {
                [None, Some(0.0)]
            };
            // A little more than the half of it, for no seam to be where the two meet.
            rune::el()
                .pin(Some(0.0), above, None, below)
                .size(wide, high / 2.0 + 1.0)
                .clip_soft(0.0)
                .child(strip)
        };
        let whole = rune::el()
            .key("mark")
            .pin(Some(0.0), Some(0.0), None, None)
            .size(wide, high)
            .inert()
            .a11y_hidden()
            .animated_changes()
            .opacity(if is_now { 1.0 } else { 0.0 })
            .opacity_motion(blink)
            .transition(Transition::asymmetric(
                Transition::opacity(),
                Transition::none(),
            ))
            .transition_motion(
                if far == 0.0 { Anim::INSTANT } else { blink },
                Anim::INSTANT,
            )
            .children([end(true), end(false)]);
        Some(whole)
    }

    /// The seconds in which a tooltip of Windows comes and goes.
    pub(crate) fn fades_help(&self) -> [f64; 2] {
        if self.smooth {
            [OPENS, FADES].map(f64::from)
        } else {
            [0.0; 2]
        }
    }

    /// `el`, the sign in a box that is ticked: in the manner of Windows it is drawn from its left to its
    /// right, and quickly wiped away the same way.
    pub(crate) fn ticks(&self, el: El) -> El {
        if !self.smooth || !self.is_windows() {
            return el;
        }
        el.key("tick")
            .animated_changes()
            .transition(Transition::asymmetric(
                Transition::reveal(Edge::Leading),
                Transition::reveal(Edge::Trailing),
            ))
            .transition_motion(TICKS, WIPES)
            .transition_opacity_motion(Anim::INSTANT, WIPES)
    }

    /// `el`, a small part of something that is pressed, which goes from one side of it to the
    /// other.
    pub(crate) fn turns(&self, el: El) -> El {
        if !self.smooth {
            return el;
        }
        // Among lines that come and go what is in one stands still without `animate_layout`.
        el.animated_changes()
            .animate_layout()
            .frame_motion(if self.is_windows() {
                SWITCHES
            } else {
                self.opening()
            })
            .transition(Transition::none())
    }

    /// `el`, one of a few cards that nobody asked for: it comes `from` there once and fades when
    /// it goes, and the others make room for it and close up after it.
    pub fn comes_by_itself(&self, el: El, from: Whence) -> El {
        if !self.smooth {
            return el;
        }
        self.moves(comes(el, from, 0))
            .transition(Transition::opacity())
            .transition_motion(Anim::INSTANT, self.closing())
    }

    /// `el`, one of some tabs that share the room of a bar in the manner of macOS: a new one comes
    /// `far` points from the right, and the others make room for it and close up after it.
    pub fn shares(&self, el: El, far: f32) -> El {
        if !self.smooth {
            return el;
        }
        let (comes, goes) = (Transition::offset(far, 0.0), Transition::none());
        el.animated_changes()
            .frame_motion(spring(TABS))
            .transition(Transition::asymmetric(comes, goes))
            .transition_motion(spring(TABS), Anim::INSTANT)
    }

    /// `el`, which came into sight for the `times`th time, `from` there. It begins anew when
    /// `times` is another number, and stands still with none. What a folder shows changes at once in
    /// the manner of macOS.
    pub fn arrives(&self, el: El, times: Option<(Whence, u32)>) -> El {
        match times.filter(|_| self.smooth && !self.is_mac()) {
            Some((from, times)) => comes(el, from, times),
            None => el,
        }
    }

    /// `el`, a page of the tour that is turned to, `from` there. The tour is looked at and not
    /// worked in, so this and [`draws`](Self::draws) ask only whether anything moves at all.
    pub fn turns_to(&self, el: El, from: Option<Whence>) -> El {
        let Some(from) = from.filter(|_| !self.still) else {
            return el;
        };
        let steps = match from {
            Whence::Left | Whence::Above => TURNED_BACK,
            Whence::Right | Whence::Below => TURNED,
        };
        let turns = LoopSpec::sequence(Sequence::new(steps).release());
        el.looping(turns.essential(true))
    }

    /// `el`, a sign `wide` points wide that is drawn from its left to its right as it comes.
    pub fn draws(&self, el: El, wide: f32) -> El {
        if self.still {
            return el;
        }
        // What is seen of it grows: the window over it comes from the left, and the sign in that
        // goes the other way and so stands still.
        let from = |x: f32| {
            LoopSpec::slide(DRAWS.into(), [x, 0.0], [0.0, 0.0])
                .easing(ARRIVES)
                .essential(true)
        };
        let inner = rune::el().size(wide, wide).child(el);
        rune::el()
            .size(wide, wide)
            .clip_soft(0.0)
            .looping(from(-1.0))
            .loop_times(1)
            .child(inner.looping(from(1.0)).loop_times(1))
    }
}

/// `el`, which comes `from` there for the `times`th time.
fn comes(el: El, from: Whence, times: u32) -> El {
    let steps = match from {
        Whence::Left => FROM_LEFT,
        Whence::Right => FROM_RIGHT,
        Whence::Above => FROM_ABOVE,
        Whence::Below => FROM_BELOW,
    };
    let [one, other] = steps;
    let steps = if times.is_multiple_of(2) { one } else { other };
    el.sequence(Sequence::new(steps).release())
}
