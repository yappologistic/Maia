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
//! In the manner of macOS much less moves. What is chosen in a sidebar, a list or a menu, what a folder
//! shows, and the ground under the pointer change from one frame to the next, and a menu is there at
//! once. What does move has the times and curves that were measured on films of macOS 26.

use rune::{Anim, Beat, Curve, Easing, El, LoopSpec, Sequence, Spring, Transition};

use crate::look::Look;

/// Seconds for a change of colour, such as the ground under the pointer.
const FADES: f32 = 0.083;
/// Seconds for something that opens.
const OPENS: f32 = 0.167;
/// Seconds for something that closes. Nobody waits for it, so it is quicker.
const CLOSES: f32 = 0.1;
/// Seconds for something that stays and has another place now.
const MOVES: f32 = 0.25;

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

/// Something comes: fast at first, and slowly into its place.
const ARRIVES: Easing = Easing::cubic(0.0, 0.0, 0.0, 1.0);
/// Something goes to another place: it sets out at once, and slowly comes to rest.
const GOES: Easing = Easing::cubic(0.55, 0.55, 0.0, 1.0);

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
            Curve::tween(CLOSES, Easing::LINEAR)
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
        let [x, y] = from.points(DROP);
        let comes = Transition::offset(x, y).combined(Transition::opacity());
        el.animated_changes()
            .frame_motion(Anim::INSTANT)
            .transition(Transition::asymmetric(comes, Transition::opacity()))
            .transition_motion(self.opening(), self.closing())
            .transition_opacity_motion(fading(), self.closing())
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

    /// `el`, the mark at the one that is chosen among the parts of `whole`: from the one that was
    /// it goes to the next.
    pub fn follows(&self, el: El, whole: &str) -> El {
        if !self.smooth {
            return el;
        }
        // With a key, or the sign beside it is taken for the one that was there before.
        el.key("mark")
            .animated_changes()
            .transition(Transition::none())
            .matched(format!("mark/{whole}"))
            .matched_in_place()
            .matched_motion(self.opening())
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
            .frame_motion(self.opening())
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
