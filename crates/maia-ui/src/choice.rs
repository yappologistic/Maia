//! Choosing: a box to tick, a switch, one of a few, one of many.

use std::rc::Rc;

use rune::{Align, Color, El, ScrollSpec, Side, Tx};

use crate::icons;
use crate::look::Look;
use crate::mac;
use crate::motion::{FADES, swells};
use crate::show::line;
use crate::style;

/// How wide the knob of a switch of Windows is at rest, while the pointer is at it, and while it is held.
const SWITCH_KNOB: [f32; 3] = [12.0, 14.0, 17.0];

/// The box of something that is chosen or not. It does nothing itself: put it in a row that is
/// [`ticked`](Look::ticked).
pub fn check(look: &Look, on: bool, some: bool) -> El {
    let side = if look.is_windows() {
        look.seen(20.0)
    } else {
        16.0
    };
    let check = check_of(look, on, some, side);
    if look.is_mac() {
        look.ringed(check)
    } else {
        check
    }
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
    if look.is_mac() {
        let (ground, sign_ink) = if filled {
            (look.mac_box(), c.on_tint)
        } else {
            (look.mac_track(), c.ink)
        };
        let sign = filled.then(|| mac::tick(some, sign_ink));
        let square = rune::row().size(side, side).center();
        let square = square.radius(look.within(mac::BOX, 0.0)).fill(ground);
        return look.mac_outlined(square, ground).children(sign);
    }
    let corner = if look.is_windows() {
        look.corner(style::TINY)
    } else {
        look.corner(4.5)
    };
    let (empty, line) = if look.is_windows() {
        (look.hollow(), look.to_be_found())
    } else {
        (c.sheet, c.faint)
    };
    let sign = filled.then(|| look.ticks(rune::icon(sign, 12.0).color(c.on_accent)));
    let whole = rune::row();
    // A tick that was there from the start is not drawn.
    let whole = if look.is_windows() {
        whole.mount_whole()
    } else {
        whole
    };
    whole
        .size(side, side)
        .center()
        .radius(corner)
        .fill(if filled { c.accent } else { empty })
        .border(1.0, if filled { c.accent } else { line })
        .children(sign)
}

/// Something that is on or off at once. `label` is what it switches.
pub fn switch<S: 'static>(
    look: &Look,
    key: impl Into<String>,
    label: &str,
    on: bool,
    set: impl Fn(&mut S, bool, &mut Tx) + 'static,
) -> El {
    if look.is_mac() {
        return mac_switch(look, key.into(), label, on, set);
    }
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
        (false, _) if is_windows => (look.hollow(), c.quiet),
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
    // The knob of Windows grows a little when the pointer comes to it, and is drawn out towards the
    // other side while it is pressed.
    let grown = is_windows && !look.smooth;
    let grown = grown.then(|| round(look.seen(1.0)).group_opacity(0.0, 1.0));
    let knob = if is_windows && look.smooth {
        let [rest, over, held] = SWITCH_KNOB;
        let aside = if on { 0.5 } else { -0.5 };
        let place = round(0.0).fill(Color::TRANSPARENT);
        let inner = rune::el().size(side, side).radius(look.corner(side * 0.5));
        place.child(swells(
            inner.fill(knob),
            over / rest,
            [held / over, 1.0],
            aside,
            FADES,
        ))
    } else if is_windows {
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
        (true, false) => track
            .border(1.0, look.to_be_found())
            .group_fill(c.ink.alpha(0.06)),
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
        look.takes_keys(whole).hover_group().press_group()
    } else {
        look.answers(whole, None)
    };
    whole
        .on_press(move |state: &mut S, tx: &mut Tx| set(state, !on, tx))
        .child(track)
        .child(look.turns(knob.key("knob")))
        .children(grown.map(|grown| look.turns(grown.key("grown"))))
}

/// The switch of macOS as it stands in a row of settings: its knob is longer than high.
fn mac_switch<S: 'static>(
    look: &Look,
    key: String,
    label: &str,
    on: bool,
    set: impl Fn(&mut S, bool, &mut Tx) + 'static,
) -> El {
    const TRACK: [f32; 2] = [36.0, 16.0];
    const KNOB: [f32; 2] = [21.0, 13.0];
    const INSET: f32 = 1.5;
    let c = &look.colors;
    let [width, height] = TRACK;
    let [long, high] = KNOB;
    // A little higher than it looks, so that it is hit.
    let over = (mac::REGULAR - height) / 2.0;
    let ground = if on { look.mac_box() } else { look.mac_track() };
    let track = rune::el()
        .pin(Some(0.0), Some(over), None, None)
        .size(width, height)
        .radius(look.within(height / 2.0, 0.0))
        .fill(ground);
    let from = if on { width - INSET - long } else { INSET };
    let knob = rune::el()
        .pin(Some(from), Some(over + INSET), None, None)
        .size(long, high)
        .radius(look.within(height / 2.0, INSET))
        .fill(look.mac_knob());
    let knob = look
        .mac_outlined(knob, look.mac_pulled())
        .shadow(1.0, 4.0, c.shadow.alpha(0.2));
    let whole = rune::el()
        .key(key)
        .size(width, mac::REGULAR)
        .radius(look.within(height / 2.0, 0.0))
        .role("switch")
        .label(label)
        .checked(on);
    look.takes_keys(whole)
        .no_focus_ring()
        .on_press(move |state: &mut S, tx: &mut Tx| set(state, !on, tx))
        .child(look.ringed(look.mac_outlined(track, ground)))
        .child(look.turns(knob.key("knob")))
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
        // On macOS the choice that holds is as high as all of them.
        let (inset, ground) = if look.is_mac() {
            (0.0, look.standard())
        } else {
            (Self::INSET, look.colors.field)
        };
        let whole = rune::row()
            .key(self.key.clone())
            .h(look.high())
            .padding(inset)
            .gap(inset)
            .radius(look.corner(style::CONTROL))
            .fill(ground)
            .role("radiogroup")
            .label(self.label.clone())
            .focus_group()
            .children(choices);
        let whole = if look.is_mac() {
            look.mac_outlined(whole, ground)
        } else {
            whole
        };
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
            .color(match (on, look.is_mac()) {
                (true, true) => c.on_tint,
                (true, false) | (false, true) => c.ink,
                (false, false) => c.quiet,
            })
            .nowrap()
            .truncate();
        let mut one = rune::row()
            .key(format!("{}/{place}", self.key))
            .h_full()
            .px(if look.is_mac() { 10.5 } else { 10.0 })
            .center()
            .radius(if look.is_mac() {
                look.corner(style::CONTROL)
            } else {
                look.corner(style::CONTROL - Self::INSET)
            })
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
        if look.is_mac() {
            let one = look.takes_keys(one);
            return if on {
                look.mac_outlined(one.fill(look.mac_chosen()), look.mac_chosen())
            } else {
                one.press_fill(c.press)
            };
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
/// The ground of the arrows of a list on a card of macOS.
const ROUND: f32 = 20.0;
/// A list of choices is never higher. Longer ones scroll.
const HIGHEST: f32 = 320.0;

/// A choice in the manner of Windows, and what is between two, as they are seen.
const OF_WINDOWS: [f32; 2] = [32.0, 4.0];

/// How much of the list stands above the line that is over the field, where the one `at` holds and lines are
/// `line` from each other. Of a list that is cut that is its last line at most, so that it never stands
/// apart from the field.
fn lines_above(at: Option<usize>, line: f32) -> f32 {
    let above = at.unwrap_or_default() as f32 * line;
    above.min(HIGHEST - 10.0 - line)
}

/// One of many, in a list that opens under the field.
pub struct Select<'a> {
    look: &'a Look,
    key: String,
    label: String,
    names: Vec<String>,
    at: Option<usize>,
    open: bool,
    width: f32,
    on_card: bool,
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
            on_card: false,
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

    /// It stands at the end of a row on a card. On macOS only its arrows have a ground there.
    #[must_use]
    pub fn on_card(mut self) -> Self {
        self.on_card = true;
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
        let (is_windows, is_mac) = (self.look.is_windows(), self.look.is_mac());
        let [tall, between] = OF_WINDOWS.map(|points| self.look.seen(points));
        let list = rune::col()
            .w_full()
            .role("listbox")
            .label(self.label.clone())
            .focus_group()
            .gap(if is_windows { between } else { 0.0 })
            .children(rows);
        let list = rune::col()
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(list);
        // On macOS and Windows the one that holds is over the field, so that its name stays where it was.
        let apart = if is_mac {
            -(self.look.high() + 5.0 + lines_above(self.at, mac::LINE))
        } else if is_windows && self.at.is_some() {
            let middle = f32::midpoint(self.look.high(), tall);
            -(middle + 4.0 + lines_above(self.at, tall + between))
        } else {
            4.0
        };
        let menu = rune::col()
            .key(format!("{}/list", self.key))
            .anchored_fit(self.key, Side::Bottom, Align::Start, apart)
            .w(self.width.max(160.0))
            .max_h(HIGHEST)
            .padding(if is_mac { 5.0 } else { 4.0 })
            .raise()
            .modal(true, move |state: &mut S| show(state, false))
            .child(list);
        let menu = self.look.floats(menu, style::MENU);
        let menu = if is_windows {
            self.look.goes(menu)
        } else {
            menu
        };
        rune::row().child(field).portal(LISTS, menu)
    }

    /// What is always there: the choice that holds.
    fn field(&self) -> El {
        let look = self.look;
        let c = &look.colors;
        let now = self.at.and_then(|at| self.names.get(at));
        let now = now.cloned().unwrap_or_default();
        if self.on_card && look.is_mac() {
            return self.mac_field_on_card(now);
        }
        // On macOS two arrows say that a list opens over it, and not under it.
        let (sign, ink, beside) = if look.is_mac() {
            (mac::arrows(c.ink), c.ink, 7.5)
        } else {
            (rune::icon(&icons::CHEVRON_DOWN, 14.0), c.quiet, 10.0)
        };
        let field = rune::row()
            .key(self.key.clone())
            .h(look.high())
            .w(self.width)
            .pl(beside)
            .pr(if look.is_mac() { 10.0 } else { 8.0 })
            .gap(6.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("combobox")
            .label(format!("{}: {now}", self.label))
            .expanded(self.open)
            .child(line(now, style::TEXT, c.ink).grow(1.0))
            .child(sign.color(ink));
        if look.is_mac() {
            return look.pushes(field, look.mac_control());
        }
        look.standing(look.answers(field, Some(look.standard())))
    }

    /// The choice `now` on a card of macOS: its name, and the arrows on a round ground.
    fn mac_field_on_card(&self, now: String) -> El {
        let look = self.look;
        let (c, ground) = (&look.colors, look.mac_control());
        let arrows = rune::row()
            .size(ROUND, ROUND)
            .center()
            .radius(look.within(ROUND / 2.0, 0.0))
            .fill(ground.rest)
            .child(mac::arrows(c.ink));
        let field = rune::row()
            .key(self.key.clone())
            .h(look.high())
            .max_w(self.width.max(200.0))
            .pl(6.0)
            .pr(3.0)
            .gap(12.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("combobox")
            .label(format!("{}: {now}", self.label))
            .expanded(self.open)
            .child(line(now, look.label(), c.ink).shrink().min_w(0.0))
            .child(look.mac_outlined(arrows, ground.rest));
        look.takes_keys(field.press_fill(ground.off))
    }

    /// The same in the manner of macOS: what the pointer or the keyboard is at has the ground of what
    /// is selected, and the one that holds only its check.
    fn mac_row(&self, place: usize, name: &str, on: bool) -> El {
        let look = self.look;
        let c = &look.colors;
        let sign = on.then(|| {
            let sign = rune::icon(&icons::CHECK, 12.0);
            sign.color(c.ink).group_color(c.on_selected)
        });
        let words = line(name.to_owned(), look.label(), c.ink).group_color(c.on_selected);
        let row = rune::row()
            .key(format!("{}/{place}", self.key))
            .w_full()
            .h(mac::REGULAR)
            .pl(5.0)
            .pr(12.0)
            .gap(3.0)
            .items_center()
            .radius(look.within(mac::ROW, 0.0))
            .role("option")
            .label(name.to_owned())
            .checked(on)
            .focus_selected(on)
            .focusable(true)
            .press_on_return()
            .hover_group_focus()
            .hover_fill(c.selected)
            .press_fill(c.selected)
            .focus_ring(2.0, -2.0, c.cursor)
            .child(rune::row().size(12.0, 12.0).children(sign))
            .child(words.grow(1.0));
        if on { row.autofocus() } else { row }
    }

    /// The choice at `place` in the list.
    fn row(&self, place: usize, name: &str) -> El {
        let look = self.look;
        let c = &look.colors;
        let on = self.at == Some(place);
        if look.is_mac() {
            return self.mac_row(place, name, on);
        }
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
            .h(if look.is_windows() {
                look.seen(OF_WINDOWS[0])
            } else {
                CHOICE
            })
            // The name is right below that in the field.
            .px(if look.is_windows() { 6.0 } else { 8.0 })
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
