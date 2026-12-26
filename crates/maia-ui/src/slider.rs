//! One number between two others, set by pulling or by keys.

use std::rc::Rc;

use rune::{Drag, El, Phase, Tx};

use crate::look::Look;

/// The width of the knob, which is also how high a slider answers.
const KNOB: f32 = 16.0;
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

    /// The element. `set` gets the number, and whether the hand has let go of it.
    pub fn el<S: 'static>(self, set: impl Fn(&mut S, f32, bool, &mut Tx) + 'static) -> El {
        let look = self.look;
        let c = &look.colors;
        let [least, most] = self.ends;
        let (step, width, now) = (self.step, self.width, self.now.clamp(least, most));
        let share = (now - least) / (most - least).max(f32::EPSILON);
        let at = share * (width - KNOB);
        let middle = (HIGH - 4.0) / 2.0;
        let bar = |from: f32, to: f32| {
            rune::el()
                .pin(Some(from), Some(middle), None, None)
                .size((to - from).max(0.0), 4.0)
                .radius(look.corner(2.0))
        };
        let knob = rune::el()
            .pin(Some(at), Some((HIGH - KNOB) / 2.0), None, None)
            .size(KNOB, KNOB)
            .radius(look.corner(KNOB / 2.0))
            .fill(if c.dark { c.ink } else { c.sheet })
            .border(1.0, c.edge)
            .shadow(1.0, 3.0, c.shadow.alpha(0.3));
        let set = Rc::new(set);
        let (pulled, stepped, jumped) = (Rc::clone(&set), Rc::clone(&set), set);
        rune::el()
            .key(self.key)
            .size(width, HIGH)
            .role("slider")
            .label(self.label)
            .a11y_value(self.says)
            .range_value(f64::from(now), f64::from(least), f64::from(most))
            .range_step(f64::from(step))
            .focusable(true)
            .focus_ring(2.0, 0.0, c.accent)
            .radius(look.corner(6.0))
            .touch_drag_axis(true)
            .on_step(move |state: &mut S, steps, tx: &mut Tx| {
                #[expect(clippy::cast_precision_loss, reason = "steps are a few")]
                let to = now + steps as f32 * step;
                stepped(state, to.clamp(least, most), true, tx);
            })
            .on_step_limit(move |state: &mut S, end, tx: &mut Tx| {
                jumped(state, if end { most } else { least }, true, tx);
            })
            .on_drag(move |state: &mut S, drag: &mut Drag, tx: &mut Tx| {
                let share = ((drag.x - KNOB / 2.0) / (width - KNOB)).clamp(0.0, 1.0);
                let to = least + share * (most - least);
                let to = ((to / step).round() * step).clamp(least, most);
                pulled(state, to, drag.phase == Phase::Up, tx);
            })
            .child(bar(0.0, width).fill(c.faint.mix(c.sheet, 0.45)))
            .child(bar(0.0, at + KNOB / 2.0).fill(c.accent))
            .child(knob)
    }
}
