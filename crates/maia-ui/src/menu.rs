//! Menus: lines that do something, lines that open more, and lines that part them.

use std::rc::Rc;

use rune::{Color, El, Icon, Pixels, ScrollSpec, Tx};

use crate::icons;
use crate::look::Look;
use crate::mac;
use crate::shape::Style;
use crate::show::{column_of, found, hairline, keys_at_end, keys_in_columns, line};
use crate::style;

/// What stands before a line of a menu.
#[derive(Clone, Debug)]
pub enum Sign {
    /// One of Maia's own signs.
    Icon(&'static Icon),
    /// A dot of this colour.
    Dot(Color),
    /// The icon that the theme of the desktop has under this name.
    Named(String),
}

/// A line of a menu.
#[derive(Clone, Debug)]
pub enum Item {
    /// A line that parts what is above from what is below.
    Rule,
    /// The name of what follows.
    Head(String),
    /// Something to do.
    Act(Entry),
}

/// A line of a menu that does something.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    /// What it says.
    pub label: String,
    /// What it says in fewer words beside that: a count, a program.
    pub note: String,
    /// What stands before it.
    pub sign: Option<Sign>,
    /// The letters of what it says that were looked for, counted in `char`s and in order.
    pub found: Vec<usize>,
    /// Its keys.
    pub keys: Vec<String>,
    /// Whether it is on, for what is on or off.
    pub on: Option<bool>,
    /// Whether it opens more.
    pub more: bool,
    /// Whether it cannot be used now.
    pub off: bool,
    /// Whether something is lost by it.
    pub danger: bool,
    /// Whether it was put at the top of the menu, for what can be.
    pub pinned: Option<bool>,
}

impl Item {
    /// Something to do that says `label`.
    pub fn act(label: impl Into<String>) -> Self {
        Self::Act(Entry {
            label: label.into(),
            ..Entry::default()
        })
    }

    /// What it is when it does something.
    pub fn entry(&self) -> Option<&Entry> {
        match self {
            Self::Act(entry) => Some(entry),
            Self::Rule | Self::Head(_) => None,
        }
    }

    /// The same line after `set`, when it does something.
    #[must_use]
    pub fn with(mut self, set: impl FnOnce(&mut Entry)) -> Self {
        if let Self::Act(entry) = &mut self {
            set(entry);
        }
        self
    }

    /// With a sign before it.
    #[must_use]
    pub fn signed(self, icon: impl Into<Option<&'static Icon>>) -> Self {
        self.behind(icon.into().map(Sign::Icon))
    }

    /// With anything before it.
    #[must_use]
    pub fn behind(self, sign: Option<Sign>) -> Self {
        self.with(|entry| entry.sign = sign)
    }

    /// With the letters at these places in the accent.
    #[must_use]
    pub fn lit(self, places: Vec<usize>) -> Self {
        self.with(|entry| entry.found = places)
    }

    /// With a few more words, at its end.
    #[must_use]
    pub fn noted(self, words: impl Into<String>) -> Self {
        self.with(|entry| entry.note = words.into())
    }

    /// With the keys that do it.
    #[must_use]
    pub fn keyed(self, caps: Vec<String>) -> Self {
        self.with(|entry| entry.keys = caps)
    }

    /// Of something that is on or off.
    #[must_use]
    pub fn turned(self, is_on: bool) -> Self {
        self.with(|entry| entry.on = Some(is_on))
    }

    /// Faint, and not to be chosen, when `is_off`.
    #[must_use]
    pub fn off_when(self, is_off: bool) -> Self {
        self.with(|entry| entry.off = is_off)
    }

    /// That says whether it was put at the top, or that it cannot be.
    #[must_use]
    pub fn pinned(self, is: Option<bool>) -> Self {
        self.with(|entry| entry.pinned = is)
    }

    /// Something is lost by it.
    #[must_use]
    pub fn dangerous(self) -> Self {
        self.with(|entry| entry.danger = true)
    }

    /// Whether it can be chosen.
    pub fn is_live(&self) -> bool {
        self.entry().is_some_and(|entry| !entry.off)
    }

    /// The next line after `at` that can be chosen, or the one before it, round the end.
    pub fn step(items: &[Self], at: Option<usize>, forward: bool) -> Option<usize> {
        let count = items.len();
        let start = match (at, forward) {
            (Some(at), true) => at + 1,
            (Some(at), false) => at + count - 1,
            (None, true) => 0,
            (None, false) => count.checked_sub(1)?,
        };
        let turn = |step| {
            if forward {
                start + step
            } else {
                start + count - step
            }
        };
        (0..count)
            .map(|step| turn(step) % count)
            .find(|place| items.get(*place).is_some_and(Self::is_live))
    }
}

/// The lines of one menu, drawn.
pub struct Menu<'a> {
    look: &'a Look,
    key: String,
    label: String,
    items: &'a [Item],
    marked: Option<usize>,
    open: Option<usize>,
    left: bool,
    width: f32,
    top: Option<El>,
    icons: Option<Icons<'a>>,
}

/// Finds icons of the theme by their names, as far as they are there yet.
type Icons<'a> = &'a dyn Fn(&str) -> Option<Pixels>;

/// What is told of a line of a menu, by its place.
type Told<S> = Rc<dyn Fn(&mut S, usize, &mut Tx)>;

const SIGN: f32 = 15.0;

/// The measures of a menu.
struct Sizes {
    /// The height of a line.
    line: f32,
    /// The room at the edge.
    edge: f32,
    /// How thick the line around it is, which takes room too.
    around: f32,
    /// The height of a name of what follows.
    head: f32,
    /// The height of a line that parts.
    rule: f32,
}

const USUAL: Sizes = Sizes {
    line: 28.0,
    edge: 4.0,
    around: 1.0,
    head: 24.0,
    rule: 9.0,
};
const OF_MAC: Sizes = Sizes {
    line: mac::REGULAR,
    edge: 5.0,
    around: 0.0,
    head: 24.0,
    rule: 11.0,
};

impl Sizes {
    fn of(look: &Look) -> &'static Self {
        if look.is_mac() { &OF_MAC } else { &USUAL }
    }
}

/// Before the lines of a menu of macOS: up to the column of the checks, how wide that is, and up to
/// what stands first where no line has a check.
const CHECKS: f32 = 5.0;
const CHECK: f32 = 12.0;
const FIRST: f32 = 11.0;

impl<'a> Menu<'a> {
    /// How far a menu that opens beside a line of another stands above that line, so that its
    /// first line is level with it.
    pub fn rise(look: &Look) -> f32 {
        let sizes = Sizes::of(look);
        sizes.edge + sizes.around
    }

    /// How high a menu with `items` and nothing above them is where there is room for it.
    pub fn height(look: &Look, items: &[Item]) -> f32 {
        let sizes = Sizes::of(look);
        let high = |item: &Item| match item {
            Item::Rule => sizes.rule,
            Item::Head(_) => sizes.head,
            Item::Act(_) => sizes.line,
        };
        items.iter().map(high).sum::<f32>() + Self::rise(look) * 2.0
    }

    /// A menu with `items`. `key` is its own in the window.
    pub fn new(look: &'a Look, key: impl Into<String>, items: &'a [Item]) -> Self {
        Self {
            look,
            key: key.into(),
            label: "Menu".into(),
            items,
            marked: None,
            open: None,
            left: false,
            width: 268.0,
            top: None,
            icons: None,
        }
    }

    /// What screen readers call it.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// The line that the keyboard or the pointer is at.
    #[must_use]
    pub fn marked(mut self, at: Option<usize>) -> Self {
        self.marked = at;
        self
    }

    /// The line whose menu is open beside it.
    #[must_use]
    pub fn open(mut self, at: Option<usize>) -> Self {
        self.open = at;
        self
    }

    /// Whether the keyboard or the pointer has gone on to the menu that is open beside it.
    #[must_use]
    pub fn left(mut self, left: bool) -> Self {
        self.left = left;
        self
    }

    /// How wide it is, 268 without this.
    #[must_use]
    pub fn width(mut self, points: f32) -> Self {
        self.width = points;
        self
    }

    /// Something above its lines, such as a field that narrows them down.
    #[must_use]
    pub fn top(mut self, top: Option<El>) -> Self {
        self.top = top;
        self
    }

    /// Where it has the icons of the theme from.
    #[must_use]
    pub fn icons(mut self, icons: Icons<'a>) -> Self {
        self.icons = Some(icons);
        self
    }

    /// The key of the line at `place`, which what it opens stands beside.
    pub fn line_key(key: &str, place: usize) -> String {
        format!("{key}/{place}")
    }

    /// The element, without a place yet. `point` hears which line the pointer comes to, `choose`
    /// which is chosen and `pin` which is put at the top or taken from there.
    pub fn el<S: 'static>(
        self,
        point: impl Fn(&mut S, usize, &mut Tx) + 'static,
        choose: impl Fn(&mut S, usize, &mut Tx) + 'static,
        pin: impl Fn(&mut S, usize, &mut Tx) + 'static,
    ) -> El {
        let look = self.look.on_glass();
        Menu {
            look: &look,
            ..self
        }
        .drawn(point, choose, pin)
    }

    /// The same, when its look is that of what it stands on.
    fn drawn<S: 'static>(
        mut self,
        point: impl Fn(&mut S, usize, &mut Tx) + 'static,
        choose: impl Fn(&mut S, usize, &mut Tx) + 'static,
        pin: impl Fn(&mut S, usize, &mut Tx) + 'static,
    ) -> El {
        let look = self.look;
        let (point, choose, pin): (Told<S>, Told<S>, Told<S>) =
            (Rc::new(point), Rc::new(choose), Rc::new(pin));
        let mut entries = self.items.iter().filter_map(Item::entry);
        let signs = entries.any(|entry| entry.sign.is_some() || entry.on.is_some());
        let lines = self.items.iter().enumerate().map(|(place, item)| {
            let entry = match item {
                Item::Rule => return self.rule(),
                Item::Head(name) => return self.head(name),
                Item::Act(entry) => entry,
            };
            let row = self.line(entry, place, signs, &pin);
            if entry.off {
                let share = if look.is_mac() { 0.3 } else { 0.42 };
                return self.beside_edge(row.opacity(share));
            }
            let (point, choose) = (Rc::clone(&point), Rc::clone(&choose));
            let pressed = if look.is_mac() {
                look.colors.selected
            } else {
                look.colors.press
            };
            let row = row
                .press_fill(pressed)
                .on_hover_change(move |state: &mut S, over, tx: &mut Tx| {
                    if over {
                        point(state, place, tx);
                    }
                })
                .on_press(move |state: &mut S, tx: &mut Tx| choose(state, place, tx));
            self.beside_edge(row)
        });
        let list = rune::col()
            .w_full()
            .instant_changes()
            .role("menu")
            .label(self.label.clone());
        let list = rune::col()
            .key(format!("{}/lines", self.key))
            .w_full()
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(list.children(lines));
        let top = self.top.take();
        let top = top.map(|top| self.beside_edge(top).instant_changes());
        let menu = rune::col()
            .key(self.key)
            .w(self.width)
            .py(Sizes::of(look).edge)
            .px(if look.is_windows() {
                0.0
            } else {
                Sizes::of(look).edge
            })
            .raise()
            .children(top.map(El::mount_whole))
            .child(list.mount_whole());
        look.floats(menu, style::MENU)
    }

    /// `row` with the room beside it that the menu has itself, except in the manner of Windows,
    /// where the lines that part go from edge to edge.
    fn beside_edge(&self, row: El) -> El {
        if self.look.is_windows() {
            rune::col().w_full().px(USUAL.edge).child(row)
        } else {
            row
        }
    }

    fn rule(&self) -> El {
        let line = hairline(self.look);
        let high = Sizes::of(self.look).rule;
        let around = (high - 1.0) / 2.0;
        let beside = match self.look.style {
            Style::Own => 8.0,
            Style::Windows => 0.0,
            Style::Mac => FIRST,
        };
        rune::el()
            .w_full()
            .h(high)
            .px(beside)
            .py(around)
            .child(line)
    }

    /// A line that parts what is above the lines of a menu from them. In the manner of Windows it
    /// goes from edge to edge, as the others do.
    pub fn top_rule(look: &Look) -> El {
        if look.is_windows() {
            rune::rule(look.hair(), look.colors.line).mx(-USUAL.edge)
        } else {
            rune::el().h(look.hair()).fill(look.colors.line)
        }
    }

    fn head(&self, name: &str) -> El {
        let (font, beside) = if self.look.is_mac() {
            (style::HEAD, self.first())
        } else {
            (style::SMALL, 8.0)
        };
        let name = line(name.to_owned(), font, self.look.colors.quiet);
        let high = Sizes::of(self.look).head;
        let row = rune::row().w_full().h(high).pl(beside).pr(8.0);
        // It is nearer to the lines it is for.
        let row = if self.look.is_mac() { row.pt(4.0) } else { row };
        self.beside_edge(row.items_center().child(name))
    }

    /// Whether a line of it has a check, for which macOS has a column of its own.
    fn has_checks(&self) -> bool {
        let mut entries = self.items.iter().filter_map(Item::entry);
        entries.any(|entry| entry.on.is_some())
    }

    /// From the edge of a line of macOS to what stands first in it, besides a check.
    fn first(&self) -> f32 {
        if self.has_checks() {
            CHECKS + CHECK + 2.0
        } else {
            FIRST
        }
    }

    /// The line of `entry` in the manner of macOS, without what it does. The one that is marked has
    /// the ground of what is selected, and a quiet one while the menu beside it is used.
    fn mac_line<S: 'static>(&self, entry: &Entry, place: usize, pin: &Told<S>) -> El {
        let look = self.look;
        let c = &look.colors;
        let is_open = self.open == Some(place);
        let is_left = is_open && self.left;
        let is_loud = (self.marked == Some(place) || is_open) && !is_left;
        let there = look.in_row(is_loud);
        let mut inks = c.inks(is_loud);
        if !is_loud {
            inks.off = c.quiet;
        }
        let check = self.has_checks().then(|| {
            let check = (entry.on == Some(true)).then(|| mac::chosen(inks.name));
            rune::row().size(CHECK, CHECK).children(check)
        });
        let sign = entry.sign.is_some().then(|| {
            let ink = |own| if is_loud { inks.name } else { own };
            let sign = self.sign_of(entry.sign.as_ref(), ink(c.ink));
            rune::row().size(SIGN, SIGN).center().child(sign)
        });
        let pinned = entry.pinned.filter(|is| self.marked == Some(place) || *is);
        let menu = Menu {
            look: &there,
            key: self.key.clone(),
            label: String::new(),
            top: None,
            ..*self
        };
        let row = rune::row()
            .w_full()
            .h(mac::REGULAR)
            .pl(if check.is_some() { CHECKS } else { FIRST })
            .pr(9.0)
            .items_center()
            .radius(look.within(mac::ROW, 0.0))
            .children(check.map(|check| check.mr(2.0)))
            .children(sign.map(|sign| sign.mr(8.0)))
            .child(found(&entry.label, &entry.found, look.label(), inks).grow(1.0))
            .children(pinned.map(|is| menu.pin(place, is, Rc::clone(pin))))
            .children(menu.ends(entry).map(|end| end.ml(10.0)));
        if is_loud {
            row.fill(c.selected)
        } else if is_left {
            row.fill(c.press)
        } else {
            row
        }
    }

    /// The line of `entry`, without what it does.
    fn line<S: 'static>(&self, entry: &Entry, place: usize, signs: bool, pin: &Told<S>) -> El {
        let c = &self.look.colors;
        let mut inks = c.inks(false);
        if entry.danger {
            inks.name = c.danger;
        }
        let is_marked = self.marked == Some(place);
        let is_open = self.open == Some(place);
        let is_mac = self.look.is_mac();
        let row = if is_mac {
            self.mac_line(entry, place, pin)
        } else {
            rune::row()
                .w_full()
                .h(USUAL.line)
                .pl(8.0)
                .pr(if entry.more { 5.0 } else { 8.0 })
                .gap(9.0)
                .items_center()
                .radius(self.look.corner(style::CONTROL))
                .children(signs.then(|| self.sign(entry)))
                .child(found(&entry.label, &entry.found, style::TEXT, inks).grow(1.0))
        };
        let mut row = row
            .key(Self::line_key(&self.key, place))
            .role("menuitem")
            .label(if entry.note.is_empty() {
                entry.label.clone()
            } else {
                format!("{}, {}", entry.label, entry.note)
            })
            .disabled(entry.off)
            .focusable(true)
            .no_focus_ring();
        if let Some(on) = entry.on {
            row = row.role("menuitemcheckbox").checked(on);
        }
        if is_mac {
            return if entry.more {
                row.expanded(is_open)
            } else {
                row
            };
        }
        // Before what is at the edge, which stays where it is as the pointer passes.
        // That those at the top are pinned is plain, and in the manner of Windows not said.
        let is_quiet = self.look.is_windows();
        let pinned = entry.pinned.filter(|is| is_marked || (*is && !is_quiet));
        row = row.children(pinned.map(|is| self.pin(place, is, Rc::clone(pin))));
        row = row.children(self.ends(entry));
        if entry.more {
            row = row.expanded(is_open);
        }
        if is_marked || is_open {
            row = row.fill(c.hover);
        }
        row
    }

    /// What stands at the end of the line of `entry`: its note, its keys, and that it opens more.
    fn ends(&self, entry: &Entry) -> impl Iterator<Item = El> {
        let c = &self.look.colors;
        let note = (!entry.note.is_empty())
            .then(|| line(entry.note.clone(), style::META, c.quiet).max_w(self.width * 0.5));
        let keys = (!entry.keys.is_empty()).then(|| {
            if self.look.is_mac() {
                let entries = self.items.iter().filter_map(Item::entry);
                let column = column_of(entries.map(|entry| entry.keys.as_slice()));
                keys_in_columns(self.look, &entry.keys, column)
            } else {
                keys_at_end(self.look, &entry.keys, None)
            }
        });
        let more = entry.more.then(|| {
            if self.look.is_mac() {
                return mac::more(c.ink).mr(3.5);
            }
            let sign = rune::icon(&icons::CHEVRON_RIGHT, 14.0);
            rune::row()
                .size(18.0, 18.0)
                .center()
                .child(sign.color(c.quiet))
        });
        [note, keys, more].into_iter().flatten()
    }

    /// What stands before a line. A choice that is on has a check there instead.
    fn sign(&self, entry: &Entry) -> El {
        let c = &self.look.colors;
        match (&entry.sign, entry.on) {
            (Some(Sign::Dot(own)), Some(true)) => rune::icon(&icons::CHECK, SIGN).color(*own),
            (_, Some(true)) => rune::icon(&icons::CHECK, SIGN).color(c.accent_text),
            (sign, _) => self.sign_of(sign.as_ref(), if entry.danger { c.danger } else { c.quiet }),
        }
    }

    /// The `sign` before a line, in `ink` where it has no colours of its own.
    fn sign_of(&self, sign: Option<&Sign>, ink: Color) -> El {
        match sign {
            Some(Sign::Dot(color)) => rune::row()
                .size(SIGN, SIGN)
                .center()
                .child(crate::show::dot(*color, 9.0)),
            Some(Sign::Icon(icon)) => rune::icon(*icon, SIGN).color(ink),
            Some(Sign::Named(name)) => match self.icons.and_then(|icons| icons(name)) {
                Some(pixels) => rune::el().size(SIGN, SIGN).pixels(&pixels),
                None => rune::icon(&icons::APP_WINDOW, SIGN).color(self.look.colors.quiet),
            },
            None => rune::el().size(SIGN, SIGN),
        }
    }

    /// The pin at the end of a line: what a press does on the marked one, that it is pinned on
    /// the others.
    fn pin<S: 'static>(&self, place: usize, pinned: bool, pin: Told<S>) -> El {
        let look = self.look;
        let c = &look.colors;
        let is_marked = self.marked == Some(place);
        let (sign, ink) = match (is_marked, pinned) {
            (true, true) => (&icons::PIN_OFF, c.quiet),
            (true, false) => (&icons::PIN, c.quiet),
            (false, _) => (&icons::PIN, c.faint),
        };
        rune::row()
            .key(format!("{}/{place}/pin", self.key))
            .size(18.0, 18.0)
            .center()
            .radius(look.corner(style::TINY))
            .hover_fill(c.press)
            // The keyboard has a key of its own for it, and screen readers with it.
            .a11y_hidden()
            .child(rune::icon(sign, 13.0).color(ink))
            .on_press(move |state: &mut S, tx: &mut Tx| pin(state, place, tx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepping_passes_over_what_cannot_be_chosen() {
        let off = Item::act("off").off_when(true);
        let items = [
            Item::Head("h".into()),
            Item::act("a"),
            Item::Rule,
            off,
            Item::act("b"),
            Item::Rule,
        ];
        assert_eq!(Item::step(&items, None, true), Some(1));
        assert_eq!(Item::step(&items, Some(1), true), Some(4));
        assert_eq!(Item::step(&items, Some(4), true), Some(1));
        assert_eq!(Item::step(&items, None, false), Some(4));
        assert_eq!(Item::step(&items, Some(4), false), Some(1));
        assert_eq!(Item::step(&items, Some(1), false), Some(4));
        assert_eq!(Item::step(&[], None, true), None);
        assert_eq!(Item::step(&[], None, false), None);
        assert_eq!(Item::step(&[Item::Rule], Some(0), true), None);
    }
}
