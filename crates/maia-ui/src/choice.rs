//! Choosing: a box to tick, a switch, one of a few, one of many.

use std::rc::Rc;

use rune::{Align, El, ScrollSpec, Side, Tx};

use crate::icons;
use crate::look::Look;
use crate::show::line;
use crate::style;

/// The box of something that is chosen or not. It does nothing itself: put it in what does.
pub fn check(look: &Look, on: bool, some: bool) -> El {
    let side = if look.is_windows() {
        look.seen(20.0)
    } else {
        16.0
    };
    check_of(look, on, some, side)
}

/// The same for a line of a list, where there is one on every line: that of Windows is smaller
/// there.
pub fn check_in_line(look: &Look, on: bool, some: bool) -> El {
    let side = if look.is_windows() {
        look.seen(16.0)
    } else {
        16.0
    };
    check_of(look, on, some, side)
}

fn check_of(look: &Look, on: bool, some: bool, side: f32) -> El {
    let c = &look.colors;
    let sign = if some { &icons::MINUS } else { &icons::CHECK };
    let filled = on || some;
    let corner = if look.is_windows() {
        look.corner(style::TINY)
    } else {
        look.corner(4.5)
    };
    rune::row()
        .size(side, side)
        .center()
        .radius(corner)
        .fill(if filled { c.accent } else { c.sheet })
        .border(1.0, if filled { c.accent } else { c.faint })
        .children(filled.then(|| rune::icon(sign, 12.0).color(c.on_accent)))
}

/// Something that is on or off at once. `label` is what it switches.
pub fn switch<S: 'static>(
    look: &Look,
    key: impl Into<String>,
    label: &str,
    on: bool,
    set: impl Fn(&mut S, bool, &mut Tx) + 'static,
) -> El {
    let c = &look.colors;
    let is_windows = look.is_windows();
    // That of Windows is longer, with a small knob in it.
    let (width, height, inset) = if is_windows {
        (look.seen(40.0), look.seen(20.0), look.seen(4.0))
    } else {
        (34.0, 20.0, 2.0)
    };
    // A little higher than it looks, so that it is hit.
    let over = (24.0 - height) / 2.0;
    let side = height - 2.0 * inset;
    // On a dark ground a knob darker than its track looks like a hole.
    let (ground, knob) = match (on, c.dark) {
        (true, _) if is_windows => (c.accent, c.on_accent),
        (false, _) if is_windows => (c.ink.alpha(0.03), c.quiet),
        (true, true) => (c.accent, c.sheet),
        (true, false) => (c.accent, c.on_accent),
        (false, false) => (c.faint.mix(c.sheet, 0.35), c.sheet),
        (false, true) => (c.press, c.quiet),
    };
    let round = |more: f32| {
        rune::el()
            .pin(
                Some(if on { width - inset - side } else { inset } - more),
                Some(over + inset - more),
                None,
                None,
            )
            .size(side + 2.0 * more, side + 2.0 * more)
            .radius(look.corner(side * 0.5 + more))
            .fill(knob)
    };
    // The knob of Windows grows a little when the pointer comes to it.
    let grown = is_windows.then(|| round(look.seen(1.0)).group_opacity(0.0, 1.0));
    let knob = if is_windows {
        round(0.0)
    } else {
        round(0.0).shadow(1.0, 2.0, c.shadow.alpha(0.25))
    };
    let track = rune::el()
        .pin(Some(0.0), Some(over), None, None)
        .size(width, height)
        .radius(look.corner(height * 0.5))
        .fill(ground);
    let track = match (is_windows, on) {
        (false, _) => track,
        (true, true) => {
            let [hover, _] = look.touched(ground).unwrap_or([ground; 2]);
            track.group_fill(hover)
        }
        (true, false) => track.border(1.0, c.quiet).group_fill(c.ink.alpha(0.08)),
    };
    let whole = rune::el()
        .key(key.into())
        .size(width, height + 2.0 * over)
        .radius(look.corner(height * 0.5))
        .role("switch")
        .label(label)
        .checked(on);
    let whole = if is_windows {
        // The track answers in place of what is around it.
        look.takes_keys(whole).hover_group()
    } else {
        look.answers(whole, None)
    };
    whole
        .on_press(move |state: &mut S, tx: &mut Tx| set(state, !on, tx))
        .child(track)
        .child(look.turns(knob.key("knob")))
        .children(grown.map(|grown| look.turns(grown.key("grown"))))
}

/// One of a few, all of them in sight.
pub struct Segments<'a> {
    look: &'a Look,
    key: String,
    label: String,
    names: Vec<String>,
    does: Vec<&'static str>,
    at: usize,
    fills: bool,
}

impl<'a> Segments<'a> {
    /// Between its edge and a choice.
    const INSET: f32 = 2.0;

    /// The choices `names`, of which the one `at` holds. `label` is what is chosen.
    pub fn new<T: Into<String>>(
        look: &'a Look,
        key: impl Into<String>,
        label: impl Into<String>,
        names: impl IntoIterator<Item = T>,
        at: usize,
    ) -> Self {
        let names = names.into_iter().map(Into::into).collect();
        Self {
            look,
            key: key.into(),
            label: label.into(),
            names,
            does: Vec::new(),
            at,
            fills: false,
        }
    }

    /// What each choice does, said when the pointer rests on it.
    #[must_use]
    pub fn does(mut self, words: impl IntoIterator<Item = &'static str>) -> Self {
        self.does = words.into_iter().collect();
        self
    }

    /// As wide as what it is in, every choice as wide as the others.
    #[must_use]
    pub fn fills(mut self) -> Self {
        self.fills = true;
        self
    }

    /// The element. `choose` gets the place of the choice.
    pub fn el<S: 'static>(self, choose: impl Fn(&mut S, usize, &mut Tx) + 'static) -> El {
        let look = self.look;
        let choose = Rc::new(choose);
        let choices = self.names.iter().enumerate().map(|(place, name)| {
            let choose = Rc::clone(&choose);
            self.choice(place, name)
                .on_press(move |state: &mut S, tx: &mut Tx| choose(state, place, tx))
        });
        let whole = rune::row()
            .key(self.key.clone())
            .h(style::HIGH)
            .padding(Self::INSET)
            .gap(2.0)
            .radius(look.corner(style::CONTROL))
            .fill(look.colors.field)
            .role("radiogroup")
            .label(self.label.clone())
            .focus_group()
            .children(choices);
        if self.fills {
            whole.w_full()
        } else {
            whole.shrink().min_w(0.0)
        }
    }

    /// The choice at `place`, raised when it holds.
    fn choice(&self, place: usize, name: &str) -> El {
        let look = self.look;
        let c = &look.colors;
        let on = place == self.at;
        let text = rune::text(name.to_owned())
            .font(look.label())
            .color(if on { c.ink } else { c.quiet })
            .nowrap()
            .truncate();
        let mut one = rune::row()
            .key(format!("{}/{place}", self.key))
            .h_full()
            .px(10.0)
            .center()
            .radius(look.corner(style::CONTROL - Self::INSET))
            .role("radio")
            .checked(on)
            .focus_selected(on)
            .shrink()
            .min_w(0.0)
            .child(text);
        if let Some(does) = self.does.get(place) {
            one = look.told(one, does, &[]);
        }
        one = one.label(name.to_owned());
        if self.fills {
            one = one.grow(1.0);
        }
        if !on {
            return look.answers(one, None);
        }
        let ground = if c.dark {
            c.sheet.mix(c.ink, 0.16)
        } else {
            c.sheet
        };
        if look.is_windows() {
            return look.standing(look.answers(one, Some(look.raised_choice())));
        }
        look.outlined(look.answers(one, Some(ground)))
            .shadow(1.0, 2.0, c.shadow.alpha(0.2))
    }
}

/// The layer that the lists of [`Select`] open in. The window's root element has it.
pub const LISTS: &str = "lists";

/// How high a choice in such a list is.
const CHOICE: f32 = 28.0;

/// One of many, in a list that opens under the field.
pub struct Select<'a> {
    look: &'a Look,
    key: String,
    label: String,
    names: Vec<String>,
    at: Option<usize>,
    open: bool,
    width: f32,
}

impl<'a> Select<'a> {
    /// The choices `names`, of which the one `at` holds. `label` is what is chosen.
    pub fn new<T: Into<String>>(
        look: &'a Look,
        key: impl Into<String>,
        label: impl Into<String>,
        names: impl IntoIterator<Item = T>,
        at: Option<usize>,
    ) -> Self {
        let names = names.into_iter().map(Into::into).collect();
        let (key, label) = (key.into(), label.into());
        Self {
            look,
            key,
            label,
            names,
            at,
            open: false,
            width: 180.0,
        }
    }

    /// Whether its list is open.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// How wide it is, 180 without this.
    #[must_use]
    pub fn width(mut self, points: f32) -> Self {
        self.width = points;
        self
    }

    /// The element. `show` opens and closes the list, and `choose` gets the place of the choice.
    pub fn el<S: 'static>(
        self,
        show: impl Fn(&mut S, bool) + 'static,
        choose: impl Fn(&mut S, usize, &mut Tx) + 'static,
    ) -> El {
        let show = Rc::new(show);
        let (toggle, open) = (Rc::clone(&show), self.open);
        let field = self
            .field()
            .on_press(move |state: &mut S| toggle(state, !open));
        if !open {
            return field;
        }
        let choose = Rc::new(choose);
        let rows = self.names.iter().enumerate().map(|(place, name)| {
            let (choose, show) = (Rc::clone(&choose), Rc::clone(&show));
            self.row(place, name)
                .on_press(move |state: &mut S, tx: &mut Tx| {
                    show(state, false);
                    choose(state, place, tx);
                })
        });
        let list = rune::col()
            .w_full()
            .role("listbox")
            .label(self.label.clone())
            .focus_group()
            .children(rows);
        let list = rune::col()
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(list);
        let menu = rune::col()
            .key(format!("{}/list", self.key))
            .anchored(self.key, Side::Bottom, Align::Start, 4.0)
            .w(self.width.max(160.0))
            .max_h(320.0)
            .padding(4.0)
            .raise()
            .modal(true, move |state: &mut S| show(state, false))
            .child(list);
        rune::row()
            .child(field)
            .portal(LISTS, self.look.float(menu, style::MENU))
    }

    /// What is always there: the choice that holds.
    fn field(&self) -> El {
        let look = self.look;
        let c = &look.colors;
        let now = self.at.and_then(|at| self.names.get(at));
        let now = now.cloned().unwrap_or_default();
        let field = rune::row()
            .key(self.key.clone())
            .h(style::HIGH)
            .w(self.width)
            .pl(10.0)
            .pr(8.0)
            .gap(6.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("combobox")
            .label(format!("{}: {now}", self.label))
            .expanded(self.open)
            .child(line(now, style::TEXT, c.ink).grow(1.0))
            .child(rune::icon(&icons::CHEVRON_DOWN, 14.0).color(c.quiet));
        look.standing(look.answers(field, Some(look.standard())))
    }

    /// The choice at `place` in the list.
    fn row(&self, place: usize, name: &str) -> El {
        let look = self.look;
        let c = &look.colors;
        let on = self.at == Some(place);
        // The bar at its edge says the same in the manner of Windows.
        let sign = if look.is_windows() {
            None
        } else if on {
            Some(rune::icon(&icons::CHECK, 14.0).color(c.accent_text))
        } else {
            Some(rune::el().size(14.0, 14.0))
        };
        let bar = look.accent_bar().filter(|_| on);
        let row = rune::row()
            .key(format!("{}/{place}", self.key))
            .w_full()
            .h(CHOICE)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("option")
            .label(name.to_owned())
            .checked(on)
            .focus_selected(on)
            .children(sign)
            .children(bar)
            .child(line(name.to_owned(), style::TEXT, c.ink).grow(1.0));
        let row = look
            .answers(row, on.then_some(c.field))
            .focus_ring(2.0, -2.0, look.ring());
        if on { row.autofocus() } else { row }
    }
}
