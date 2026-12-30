//! Menus: lines that do something, lines that open more, and lines that part them.

use std::rc::Rc;

use rune::{Color, El, Icon, Pixels, ScrollSpec, Tx};

use crate::icons;
use crate::look::Look;
use crate::show::{found, hairline, keys_at_end, line};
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
    width: f32,
    top: Option<El>,
    icons: Option<Icons<'a>>,
}

/// Finds icons of the theme by their names, as far as they are there yet.
type Icons<'a> = &'a dyn Fn(&str) -> Option<Pixels>;

/// What is told of a line of a menu, by its place.
type Told<S> = Rc<dyn Fn(&mut S, usize, &mut Tx)>;

/// The height of a line, and the room at the edge of a menu.
const LINE: f32 = 28.0;
const SIGN: f32 = 15.0;
const EDGE: f32 = 4.0;
/// The height of a name of what follows, and of a line that parts.
const HEAD: f32 = 24.0;
const RULE: f32 = 9.0;

impl<'a> Menu<'a> {
    /// How far a menu that opens beside a line of another stands above that line, so that its
    /// first line is level with it.
    pub const RISE: f32 = EDGE + 1.0;

    /// How high a menu with `items` and nothing above them is where there is room for it.
    pub fn height(items: &[Item]) -> f32 {
        let high = |item: &Item| match item {
            Item::Rule => RULE,
            Item::Head(_) => HEAD,
            Item::Act(_) => LINE,
        };
        items.iter().map(high).sum::<f32>() + Self::RISE * 2.0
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
                return self.beside_edge(row.opacity(0.42));
            }
            let (point, choose) = (Rc::clone(&point), Rc::clone(&choose));
            let row = row
                .press_fill(look.colors.press)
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
            .py(EDGE)
            .px(if look.is_windows() { 0.0 } else { EDGE })
            .raise()
            .children(top)
            .child(list);
        look.float(menu, style::MENU)
    }

    /// `row` with the room beside it that the menu has itself, except in the manner of Windows,
    /// where the lines that part go from edge to edge.
    fn beside_edge(&self, row: El) -> El {
        if self.look.is_windows() {
            rune::col().w_full().px(EDGE).child(row)
        } else {
            row
        }
    }

    fn rule(&self) -> El {
        let line = hairline(self.look);
        let around = (RULE - 1.0) / 2.0;
        let beside = if self.look.is_windows() { 0.0 } else { 8.0 };
        rune::el()
            .w_full()
            .h(RULE)
            .px(beside)
            .py(around)
            .child(line)
    }

    /// A line that parts what is above the lines of a menu from them. In the manner of Windows it
    /// goes from edge to edge, as the others do.
    pub fn top_rule(look: &Look) -> El {
        if look.is_windows() {
            rune::rule(look.hair(), look.colors.line).mx(-EDGE)
        } else {
            rune::el().h(look.hair()).fill(look.colors.line)
        }
    }

    fn head(&self, name: &str) -> El {
        let name = line(name.to_owned(), style::SMALL, self.look.colors.quiet);
        let row = rune::row().w_full().h(HEAD).px(8.0);
        self.beside_edge(row.items_center().child(name))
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
        let mut row = rune::row()
            .key(Self::line_key(&self.key, place))
            .w_full()
            .h(LINE)
            .pl(8.0)
            .pr(if entry.more { 5.0 } else { 8.0 })
            .gap(9.0)
            .items_center()
            .radius(self.look.corner(style::CONTROL))
            .role("menuitem")
            .label(if entry.note.is_empty() {
                entry.label.clone()
            } else {
                format!("{}, {}", entry.label, entry.note)
            })
            .disabled(entry.off)
            .focusable(true)
            .no_focus_ring()
            .children(signs.then(|| self.sign(entry)))
            .child(found(&entry.label, &entry.found, style::TEXT, inks).grow(1.0));
        if let Some(on) = entry.on {
            row = row.role("menuitemcheckbox").checked(on);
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
        let keys = (!entry.keys.is_empty()).then(|| keys_at_end(self.look, &entry.keys));
        let more = entry.more.then(|| {
            let sign = rune::icon(&icons::CHEVRON_RIGHT, 14.0).color(c.quiet);
            rune::row().size(18.0, 18.0).center().child(sign)
        });
        [note, keys, more].into_iter().flatten()
    }

    /// What stands before a line. A choice that is on has a check there instead.
    fn sign(&self, entry: &Entry) -> El {
        let c = &self.look.colors;
        match (&entry.sign, entry.on) {
            (Some(Sign::Dot(own)), Some(true)) => rune::icon(&icons::CHECK, SIGN).color(*own),
            (_, Some(true)) => rune::icon(&icons::CHECK, SIGN).color(c.accent_text),
            (Some(Sign::Dot(color)), _) => rune::row()
                .size(SIGN, SIGN)
                .center()
                .child(crate::show::dot(*color, 9.0)),
            (Some(Sign::Icon(icon)), _) => {
                rune::icon(*icon, SIGN).color(if entry.danger { c.danger } else { c.quiet })
            }
            (Some(Sign::Named(name)), _) => match self.icons.and_then(|icons| icons(name)) {
                Some(pixels) => rune::el().size(SIGN, SIGN).pixels(&pixels),
                None => rune::icon(&icons::APP_WINDOW, SIGN).color(c.quiet),
            },
            (None, _) => rune::el().size(SIGN, SIGN),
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
