//! One number between two others, set by pulling or by keys.

use std::rc::Rc;

use rune::{Drag, El, Phase, Tx};

use crate::look::Look;
use crate::motion::{MOVES, swells};
use crate::shape::Style;
use crate::show::dot;

/// The width of the knob, which is also how high a slider answers.
const KNOB: f32 = 16.0;
/// The dot in the middle of the knob of Windows, as it is seen: at rest, while the pointer is at the slider
/// and while it is held.
const DOT: [f32; 3] = [10.3, 14.0, 8.5];
/// How high it answers, so that a hand need not hit the knob.
const HIGH: f32 = 28.0;

/// A number to set by pulling a knob.
pub struct Slider<'a> {
    look: &'a Look,
    key: String,
    label: String,
    says: String,
    now: f32,
    ends: [f32; 2],
    step: f32,
    width: f32,
    is_small: bool,
}

impl<'a> Slider<'a> {
    /// One for `label`, at `now` between `ends`.
    pub fn new(
        look: &'a Look,
        key: impl Into<String>,
        label: impl Into<String>,
        now: f32,
        ends: [f32; 2],
    ) -> Self {
        Self {
            look,
            key: key.into(),
            label: label.into(),
            says: String::new(),
            now,
            ends,
            step: 1.0,
            width: 132.0,
            is_small: false,
        }
    }

    /// Goes in steps of `step`.
    #[must_use]
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// The value in words, for screen readers.
    #[must_use]
    pub fn says(mut self, words: impl Into<String>) -> Self {
        self.says = words.into();
        self
    }

    /// How wide it is, 132 without this.
    #[must_use]
    pub fn width(mut self, points: f32) -> Self {
        self.width = points;
        self
    }

    /// A smaller one where the style has two sizes, as macOS does for the line below a list.
    #[must_use]
    pub fn small(mut self) -> Self {
        self.is_small = true;
        self
    }

    /// The element. `set` gets the number, and whether the hand has let go of it.
    pub fn el<S: 'static>(self, set: impl Fn(&mut S, f32, bool, &mut Tx) + 'static) -> El {
        let look = self.look;
        let c = &look.colors;
        let is_mac = look.is_mac();
        let [least, most] = self.ends;
        let (step, width, now) = (self.step, self.width, self.now.clamp(least, most));
        let share = (now - least) / (most - least).max(f32::EPSILON);
        // The knob of Windows has the accent in its middle.
        let [knob_wide, knob_high, way] = match (look.style, self.is_small) {
            (Style::Own, _) => [KNOB, KNOB, 4.0],
            (Style::Windows, _) => [18.0, 18.0, 4.0],
            (Style::Mac, false) => [20.0, 16.0, 6.0],
            (Style::Mac, true) => [17.5, 14.0, 4.0],
        };
        let at = share * (width - knob_wide);
        let middle = (HIGH - way) / 2.0;
        let bar = |from: f32, to: f32| {
            rune::el()
                .pin(Some(from), Some(middle), None, None)
                .size((to - from).max(0.0), way)
                .radius(look.corner(way / 2.0))
        };
        let way_of = |bar: El, ground| {
            let bar = bar.fill(ground);
            if is_mac {
                look.mac_outlined(bar, ground)
            } else {
                bar
            }
        };
        let knob = rune::el()
            .pin(Some(at), Some((HIGH - knob_high) / 2.0), None, None)
            .size(knob_wide, knob_high)
            .radius(look.corner(knob_high / 2.0));
        let knob = if is_mac {
            look.ringed(look.mac_outlined(knob, look.mac_pulled()))
        } else {
            knob.border(1.0, c.edge)
        };
        let knob = knob.shadow(1.0, 3.0, c.shadow.alpha(0.3));
        let knob = match (look.is_windows(), c.dark) {
            _ if is_mac => knob.fill(look.mac_pulled()),
            (true, dark) => {
                let ground = if dark {
                    maia_theme::between(c.raised, c.ink, 0.1)
                } else {
                    c.raised
                };
                let knob = knob.fill(ground);
                let [rest, over, held] = DOT.map(|wide| look.seen(wide));
                if look.smooth {
                    let held = [held / over; 2];
                    let dot = swells(dot(c.accent, rest), over / rest, held, 0.0, MOVES);
                    let inset = (knob_wide - rest) / 2.0;
                    knob.child(dot.pin(Some(inset), Some(inset), None, None))
                } else {
                    let dot = |wide: f32| {
                        let inset = (knob_wide - wide) / 2.0;
                        dot(c.accent, wide).pin(Some(inset), Some(inset), None, None)
                    };
                    let over = dot(over).group_opacity(0.0, 1.0);
                    knob.child(dot(rest)).child(over)
                }
            }
            (false, true) => knob.fill(c.ink),
            (false, false) => knob.fill(c.sheet),
        };
        let set = Rc::new(set);
        let (pulled, stepped, jumped) = (Rc::clone(&set), Rc::clone(&set), set);
        let whole = rune::el().key(self.key).size(width, HIGH);
        let whole = if look.is_windows() {
            whole.hover_group().press_group()
        } else {
            whole
        };
        let whole = if is_mac {
            whole.no_focus_ring()
        } else {
            whole.focus_ring(2.0, 0.0, look.ring())
        };
        whole
            .role("slider")
            .label(self.label)
            .a11y_value(self.says)
            .range_value(f64::from(now), f64::from(least), f64::from(most))
            .range_step(f64::from(step))
            .focusable(true)
            .radius(look.corner(6.0))
            .touch_drag_axis(true)
            .on_step(move |state: &mut S, steps, tx: &mut Tx| {
                let to = now + steps as f32 * step;
                stepped(state, to.clamp(least, most), true, tx);
            })
            .on_step_limit(move |state: &mut S, end, tx: &mut Tx| {
                jumped(state, if end { most } else { least }, true, tx);
            })
            .on_drag(move |state: &mut S, drag: &mut Drag, tx: &mut Tx| {
                let share = ((drag.x - knob_wide / 2.0) / (width - knob_wide)).clamp(0.0, 1.0);
                let to = least + share * (most - least);
                let to = ((to / step).round() * step).clamp(least, most);
                pulled(state, to, drag.phase == Phase::Up, tx);
            })
            .child(way_of(
                bar(0.0, width),
                match look.style {
                    Style::Mac => look.mac_track(),
                    Style::Windows => maia_theme::seen(look.to_be_found(), c.sheet),
                    Style::Own => c.faint.mix(c.sheet, 0.45),
                },
            ))
            .child(way_of(
                bar(0.0, at + knob_wide / 2.0),
                if is_mac { look.mac_box() } else { c.lit },
            ))
            .child(knob)
    }
}
