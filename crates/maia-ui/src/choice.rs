//! Choosing: a box to tick, a switch, one of a few, one of many.

use std::rc::Rc;

use rune::{Align, El, ScrollSpec, Side, Tx};

use crate::icons;
use crate::look::Look;
use crate::show::line;
use crate::style;

/// The box of something that is chosen or not. It does nothing itself: put it in what does.
pub fn check(look: &Look, on: bool, some: bool) -> El {
    let c = &look.colors;
    let sign = if some { &icons::MINUS } else { &icons::CHECK };
    let filled = on || some;
    rune::row()
        .size(16.0, 16.0)
        .center()
        .radius(look.corner(4.5))
        .fill(if filled { c.accent } else { c.sheet })
        .border(1.0, if filled { c.accent } else { c.faint })
        .motion(look.quick())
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
    let (width, height, inset) = (34.0, 20.0, 2.0);
    // A little higher than it looks, so that it is hit.
    let over = 2.0;
    let side = height - 2.0 * inset;
    // On a dark ground a knob darker than its track looks like a hole.
    let (ground, knob) = match (on, c.dark) {
        (true, true) => (c.accent, c.sheet),
        (true, false) => (c.accent, c.on_accent),
        (false, false) => (c.faint.mix(c.sheet, 0.35), c.sheet),
        (false, true) => (c.press, c.quiet),
    };
    let knob = rune::el()
        .pin(
            Some(if on { width - inset - side } else { inset }),
            Some(over + inset),
            None,
            None,
        )
        .size(side, side)
        .radius(look.corner(side * 0.5))
        .fill(knob)
        .shadow(1.0, 2.0, c.shadow.alpha(0.25))
        .motion(look.quick());
    let track = rune::el()
        .pin(Some(0.0), Some(over), None, None)
        .size(width, height)
        .radius(look.corner(height * 0.5))
        .fill(ground)
        .motion(look.quick());
    let whole = rune::el()
        .key(key.into())
        .size(width, height + 2.0 * over)
        .radius(look.corner(height * 0.5))
        .role("switch")
        .label(label)
        .checked(on);
    look.answers(whole, None)
        .on_press(move |state: &mut S, tx: &mut Tx| set(state, !on, tx))
        .child(track)
        .child(knob)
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
        let c = &look.colors;
        let choose = Rc::new(choose);
        let inset = 2.0;
        let mut whole = rune::row()
            .key(self.key.clone())
            .h(style::HIGH)
            .padding(inset)
            .gap(2.0)
            .radius(look.corner(style::CONTROL))
            .fill(c.field)
            .role("radiogroup")
            .label(self.label)
            .focus_group();
        whole = if self.fills {
            whole.w_full()
        } else {
            whole.shrink().min_w(0.0)
        };
        whole.children(self.names.into_iter().enumerate().map(|(place, name)| {
            let on = place == self.at;
            let choose = Rc::clone(&choose);
            let does = self.does.get(place).copied();
            let ink = if on { c.ink } else { c.quiet };
            let mut one = rune::row()
                .key(format!("{}/{place}", self.key))
                .h_full()
                .px(10.0)
                .center()
                .radius(look.corner(style::CONTROL - inset))
                .role("radio")
                .checked(on)
                .focus_selected(on)
                .shrink()
                .min_w(0.0)
                .child(
                    rune::text(name.clone())
                        .font(style::LABEL)
                        .color(ink)
                        .nowrap()
                        .truncate(),
                );
            if let Some(does) = does {
                one = look.told(one, does, &[]);
            }
            one = one.label(name);
            if self.fills {
                one = one.grow(1.0);
            }
            if on {
                let ground = if c.dark {
                    c.sheet.mix(c.ink, 0.16)
                } else {
                    c.sheet
                };
                one = look
                    .answers(one, Some(ground))
                    .shadow(1.0, 2.0, c.shadow.alpha(0.2));
            } else {
                one = look.answers(one, None);
            }
            one.on_press(move |state: &mut S, tx: &mut Tx| choose(state, place, tx))
        }))
    }
}

/// The layer that the lists of [`Select`] open in. The window's root element has it.
pub const LISTS: &str = "lists";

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
        let look = self.look;
        let c = &look.colors;
        let show = Rc::new(show);
        let now = self
            .at
            .and_then(|at| self.names.get(at))
            .cloned()
            .unwrap_or_default();
        let toggle = Rc::clone(&show);
        let open = self.open;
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
            .expanded(open)
            .child(line(now, style::TEXT, c.ink).grow(1.0))
            .child(rune::icon(&icons::CHEVRON_DOWN, 14.0).color(c.quiet));
        let field = look
            .answers(field, Some(c.field))
            .on_press(move |state: &mut S| toggle(state, !open));
        if !open {
            return field;
        }
        let choose = Rc::new(choose);
        let mut list = rune::col()
            .w_full()
            .role("listbox")
            .label(self.label)
            .focus_group();
        for (place, name) in self.names.into_iter().enumerate() {
            let on = self.at == Some(place);
            let (choose, show) = (Rc::clone(&choose), Rc::clone(&show));
            let sign = if on {
                rune::icon(&icons::CHECK, 14.0).color(c.accent_text)
            } else {
                rune::el().size(14.0, 14.0)
            };
            let row = rune::row()
                .key(format!("{}/{place}", self.key))
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .role("option")
                .label(name.clone())
                .checked(on)
                .focus_selected(on)
                .child(sign)
                .child(line(name, style::TEXT, c.ink).grow(1.0));
            let mut row = look
                .answers(row, on.then_some(c.field))
                .focus_ring(2.0, -2.0, c.accent)
                .on_press(move |state: &mut S, tx: &mut Tx| {
                    show(state, false);
                    choose(state, place, tx);
                });
            if on {
                row = row.autofocus();
            }
            list = list.child(row);
        }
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
            .transition(look.pops())
            .motion(look.quick())
            .modal(true, move |state: &mut S| show(state, false))
            .child(list);
        rune::row()
            .child(field)
            .portal(LISTS, look.float(menu, style::MENU))
    }
}
