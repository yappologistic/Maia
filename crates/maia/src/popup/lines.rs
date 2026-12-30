//! The lines of a menu while it is put together: commands, deeds of their own, menus in the
//! menu, and the row of signs at its top.

use std::rc::Rc;

use maia_config::Command;
use maia_ui::{Entry, Item, icons};
use rune::{Icon, Tx};

use crate::app::App;
use crate::keys;
use crate::palette::{Typed, sign};

type Deed = Rc<dyn Fn(&mut App, &mut Tx)>;

/// Lines found at most. More are not read, and a word more finds the one that is meant.
const FOUND: usize = 40;

/// What the names begin with that actions of the person are remembered by.
pub const OWN: &str = "custom:";

/// What a line of a menu does.
#[derive(Clone)]
pub(super) enum Act {
    None,
    Command(Command),
    Do(Deed),
    More(Rc<Lines>),
}

/// What a line does, and the name it is remembered by when it is put at the top.
#[derive(Clone)]
pub(super) struct Line {
    pub act: Act,
    pub id: String,
}

/// A sign in the row at the top of a menu.
#[derive(Clone)]
pub(super) struct Sign {
    pub command: Command,
    pub icon: &'static Icon,
    pub label: String,
    pub keys: Vec<String>,
    pub off: bool,
}

/// Lines being put together for a menu.
#[derive(Clone, Default)]
pub struct Lines {
    pub(super) items: Vec<Item>,
    pub(super) deeds: Vec<Line>,
    pub(super) bar: Vec<Sign>,
    pub(super) searched: bool,
    pub(super) pins: bool,
    pub(super) sized: bool,
}

impl Lines {
    /// No lines yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// With the size of the items at its top.
    #[must_use]
    pub fn sized(mut self) -> Self {
        self.sized = true;
        self
    }

    /// With a field at the top in which the person types what is wanted. A menu without one goes
    /// to the line that begins with the letter typed.
    #[must_use]
    pub fn searched(mut self) -> Self {
        self.searched = true;
        self
    }

    /// The person can put lines of it at its top, where they stay in every menu like it.
    #[must_use]
    pub fn pinnable(mut self) -> Self {
        self.pins = true;
        self.searched()
    }

    fn add(&mut self, item: Item, act: Act, id: &str) -> &mut Self {
        self.items.push(item);
        self.deeds.push(Line { act, id: id.into() });
        self
    }

    /// Whether there is nothing in it.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.bar.is_empty()
    }

    /// A line across, unless there is nothing above it.
    pub fn rule(&mut self) -> &mut Self {
        match self.items.last() {
            None | Some(Item::Rule) => self,
            Some(_) => self.add(Item::Rule, Act::None, ""),
        }
    }

    /// The name of what follows.
    pub fn head(&mut self, name: &str) -> &mut Self {
        self.add(Item::Head(name.to_owned()), Act::None, "")
    }

    /// `command` under its own name.
    pub fn command(
        &mut self,
        app: &App,
        command: Command,
        icon: Option<&'static Icon>,
    ) -> &mut Self {
        self.named(app, command, icon, command.info().title)
    }

    /// `command` under its own name, if there is something for it to do.
    pub fn offer(&mut self, app: &App, command: Command, icon: Option<&'static Icon>) -> &mut Self {
        if app.can(command) {
            self.command(app, command, icon);
        }
        self
    }

    /// The same for several, each with its own sign.
    pub fn offer_all(&mut self, app: &App, commands: &[Command]) -> &mut Self {
        for command in commands {
            self.offer(app, *command, Some(sign(*command)));
        }
        self
    }

    /// `command` called `name` here, if there is something for it to do.
    pub fn offer_named(&mut self, app: &App, command: Command, name: &str) -> &mut Self {
        if app.can(command) {
            self.named(app, command, None, name);
        }
        self
    }

    /// `command` called `name` here. Nothing where the system has no such command.
    pub fn named(
        &mut self,
        app: &App,
        command: Command,
        icon: Option<&'static Icon>,
        name: &str,
    ) -> &mut Self {
        if !command.is_here() {
            return self;
        }
        let mut item = Item::act(name)
            .signed(icon)
            .keyed(keys::caps(&app.keymap, command))
            .off_when(!app.can(command));
        if let Some(on) = app.is_on(command) {
            item = item.turned(on);
        }
        if matches!(command, Command::DeletePermanent | Command::EmptyTrash) {
            item = item.dangerous();
        }
        self.add(item, Act::Command(command), command.info().id)
    }

    /// A line of its own.
    pub fn line(&mut self, item: Item, deed: impl Fn(&mut App, &mut Tx) + 'static) -> &mut Self {
        self.add(item, Act::Do(Rc::new(deed)), "")
    }

    /// A line of its own that can be put at the top, where it is known as `id`.
    pub fn known(
        &mut self,
        id: &str,
        item: Item,
        deed: impl Fn(&mut App, &mut Tx) + 'static,
    ) -> &mut Self {
        self.add(item, Act::Do(Rc::new(deed)), id)
    }

    /// The lines of `inner` in a menu that opens beside this one. Nothing when none of them can
    /// be chosen.
    pub fn more(&mut self, name: &str, icon: Option<&'static Icon>, mut inner: Self) -> &mut Self {
        inner.trim();
        if !inner.items.iter().any(Item::is_live) {
            return self;
        }
        let item = Item::act(name).signed(icon).with(|entry| entry.more = true);
        self.add(item, Act::More(Rc::new(inner)), "")
    }

    /// `command` as a sign in the row at the top.
    pub fn sign(&mut self, app: &App, command: Command, icon: &'static Icon) -> &mut Self {
        self.bar.push(Sign {
            command,
            icon,
            label: command.info().title.into(),
            keys: keys::caps(&app.keymap, command),
            off: !app.can(command),
        });
        self
    }

    /// A short menu of the same: the lines that `stays` knows by what they are called, and all
    /// others in a menu "More" that is the last of them. Those a person made stay as well, and none
    /// is lost.
    #[must_use]
    pub fn tucked(self, stays: impl Fn(&str) -> bool) -> Self {
        const MORE: &str = "More";
        let mut own = Self {
            items: Vec::new(),
            deeds: Vec::new(),
            ..self
        };
        let mut more = Self::new();
        let mut last = Self::new();
        for (item, line) in self.items.into_iter().zip(self.deeds) {
            let label = item.entry().map(|entry| entry.label.as_str());
            match (&line.act, label) {
                (_, None) => {
                    own.rule();
                    more.rule();
                }
                (Act::More(inner), Some(MORE)) => {
                    last.items.extend(inner.items.iter().cloned());
                    last.deeds.extend(inner.deeds.iter().cloned());
                }
                (_, Some(name)) if stays(name) || line.id.starts_with(OWN) => {
                    own.add(item, line.act, &line.id);
                }
                _ => {
                    more.add(item, line.act, &line.id);
                }
            }
        }
        more.rule();
        more.items.append(&mut last.items);
        more.deeds.append(&mut last.deeds);
        own.more(MORE, Some(&icons::ELLIPSIS), more);
        own
    }

    /// Takes away a line across that has nothing below it.
    pub(super) fn trim(&mut self) {
        while matches!(self.items.last(), Some(Item::Rule)) {
            self.items.pop();
            self.deeds.pop();
        }
    }

    fn pairs(&self) -> impl Iterator<Item = (&Item, &Line)> {
        self.items.iter().zip(&self.deeds)
    }

    /// As it opens: what is in `pins` first, and every line that can be told whether it is.
    pub(super) fn arranged(&self, pins: &[String]) -> Self {
        if !self.pins {
            return self.clone();
        }
        let mut top = Self {
            bar: self.bar.clone(),
            searched: self.searched,
            pins: true,
            ..Self::default()
        };
        for pin in pins {
            if let Some((item, line)) = self.known_as(pin) {
                top.add(item.pinned(Some(true)), line.act, &line.id);
            }
        }
        top.rule();
        for (item, line) in self.pairs() {
            match item {
                Item::Rule => {
                    top.rule();
                }
                _ if !line.id.is_empty() && pins.contains(&line.id) => {}
                _ => {
                    let can = !line.id.is_empty();
                    let act = match &line.act {
                        Act::More(inner) => Act::More(Rc::new(inner.told(pins))),
                        act => act.clone(),
                    };
                    top.add(item.clone().pinned(can.then_some(false)), act, &line.id);
                }
            }
        }
        top.trim();
        top
    }

    fn told(&self, pins: &[String]) -> Self {
        let mut own = self.clone();
        for (item, line) in own.items.iter_mut().zip(&mut own.deeds) {
            let can = !line.id.is_empty();
            *item = item.clone().pinned(can.then(|| pins.contains(&line.id)));
            if let Act::More(inner) = &line.act {
                line.act = Act::More(Rc::new(inner.told(pins)));
            }
        }
        own
    }

    /// The line known as `id`, here or in a menu in it. One from there says which that is.
    fn known_as(&self, id: &str) -> Option<(Item, Line)> {
        let own = self.pairs().find(|(_, line)| line.id == id);
        own.map(|(item, line)| (item.clone(), line.clone()))
            .or_else(|| {
                self.pairs().find_map(|(within, line)| match &line.act {
                    Act::More(inner) => {
                        let (item, line) = inner.known_as(id)?;
                        Some((from_within(item, within), line))
                    }
                    _ => None,
                })
            })
    }

    /// Every line that can be chosen and fits `typed`, from the menus in it too, best first.
    pub(super) fn find(&self, typed: &str, pins: &[String]) -> Self {
        let typed = Typed::new(typed);
        let mut found = Vec::new();
        for sign in self.bar.iter().filter(|sign| !sign.off) {
            if let Some(rank) = typed.rank(&sign.label) {
                let item = Item::act(sign.label.clone())
                    .signed(sign.icon)
                    .keyed(sign.keys.clone())
                    .lit(typed.places(&sign.label));
                let line = Line {
                    act: Act::Command(sign.command),
                    id: String::new(),
                };
                found.push((rank, item, line));
            }
        }
        self.gather(&typed, "", &mut found);
        found.sort_by_key(|(rank, ..)| std::cmp::Reverse(*rank));
        let mut lines = Self {
            searched: self.searched,
            pins: self.pins,
            ..Self::default()
        };
        for (_, item, line) in found.into_iter().take(FOUND) {
            let pinned = (self.pins && !line.id.is_empty()).then(|| pins.contains(&line.id));
            lines.add(item.pinned(pinned), line.act, &line.id);
        }
        lines
    }

    fn gather(&self, typed: &Typed, inside: &str, found: &mut Vec<(i32, Item, Line)>) {
        for (item, line) in self.pairs() {
            let Some(Entry { label, sign, .. }) = item.entry().filter(|entry| !entry.off) else {
                continue;
            };
            if let Act::More(inner) = &line.act {
                let inside = if inside.is_empty() {
                    label.clone()
                } else {
                    format!("{inside} › {label}")
                };
                let from = found.len();
                inner.gather(typed, &inside, found);
                // One without a sign shows that of the menu it is in.
                for (_, item, _) in found.iter_mut().skip(from) {
                    if let Item::Act(own) = item {
                        own.sign = own.sign.take().or_else(|| sign.clone());
                    }
                }
                continue;
            }
            let title = match line.act {
                Act::Command(command) => command.info().title,
                _ => "",
            };
            if let Some(rank) = typed.rank_with(label, &format!("{inside} {title}")) {
                let mut item = item.clone().lit(typed.places(label));
                if !inside.is_empty() {
                    item = item.noted(inside);
                }
                found.push((rank, item, line.clone()));
            }
        }
    }
}

/// `item` of the menu that `within` opens, for a place outside of it: with the name of that menu
/// beside it, and its sign when it has none.
fn from_within(item: Item, within: &Item) -> Item {
    let Some(within) = within.entry() else {
        return item;
    };
    item.with(|entry| {
        if entry.note.is_empty() {
            entry.note.clone_from(&within.label);
        }
        entry.sign = entry.sign.take().or_else(|| within.sign.clone());
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(lines: &Lines) -> Vec<String> {
        let name = |item: &Item| match item {
            Item::Rule => "-".to_owned(),
            Item::Head(name) => format!("[{name}]"),
            Item::Act(entry) if entry.note.is_empty() => entry.label.clone(),
            Item::Act(entry) => format!("{} ({})", entry.label, entry.note),
        };
        lines.items.iter().map(name).collect()
    }

    fn sample() -> Lines {
        let mut inner = Lines::new();
        inner.known("gz", Item::act("Tar.gz"), |_, _| {});
        inner.known("zip", Item::act("Zip"), |_, _| {});
        let mut lines = Lines::new().pinnable();
        lines
            .known("open", Item::act("Open"), |_, _| {})
            .rule()
            .more("Compress", None, inner)
            .known("props", Item::act("Properties"), |_, _| {});
        lines
    }

    #[test]
    fn a_line_across_never_begins_a_menu_or_comes_twice() {
        let mut lines = Lines::new();
        lines
            .rule()
            .head("One")
            .rule()
            .rule()
            .line(Item::act("Two"), |_, _| {})
            .rule();
        lines.trim();
        assert_eq!(labels(&lines), ["[One]", "-", "Two"]);
        assert_eq!(lines.items.len(), lines.deeds.len());
    }

    #[test]
    fn a_short_menu_has_the_rest_behind_its_last_line() {
        let mut lines = sample();
        lines.known("custom:Mine", Item::act("Mine"), |_, _| {});
        let mut own = Lines::new();
        own.known("link", Item::act("Link"), |_, _| {});
        lines.more("More", None, own);
        let short = lines.clone().tucked(|name| name == "Open");
        assert_eq!(labels(&short), ["Open", "-", "Mine", "More"]);
        let more = match short.deeds.last().map(|line| &line.act) {
            Some(Act::More(more)) => labels(more),
            _ => Vec::new(),
        };
        assert_eq!(more, ["Compress", "Properties", "-", "Link"]);
        // All of it is found as before, and what was put at the top is still there.
        for name in ["open", "zip", "tar", "prop", "mine", "link"] {
            assert_eq!(
                short.find(name, &[]).items.len(),
                lines.find(name, &[]).items.len()
            );
        }
        let pins = ["zip".to_owned(), "link".to_owned()];
        assert_eq!(
            labels(&short.arranged(&pins))[..3],
            ["Zip (Compress)", "Link (More)", "-"]
        );
    }

    #[test]
    fn pinned_lines_stand_first_and_only_there() {
        let pins = ["props".to_owned(), "zip".to_owned(), "gone".to_owned()];
        let whole = sample();
        let shown = whole.arranged(&pins);
        assert_eq!(
            labels(&shown),
            ["Properties", "Zip (Compress)", "-", "Open", "-", "Compress"]
        );
        // One from a menu in the menu is still there too.
        assert_eq!(labels(&whole.arranged(&[])), labels(&whole));
        // The only line of a part leaves no line across behind.
        let shown = whole.arranged(&["open".to_owned()]);
        assert_eq!(labels(&shown), ["Open", "-", "Compress", "Properties"]);
    }

    #[test]
    fn a_search_looks_into_the_menus_in_the_menu() {
        let found = |typed: &str| labels(&sample().find(typed, &[]));
        assert_eq!(found("zip"), ["Zip (Compress)"]);
        // They stand as in the menu, whatever their names are like.
        assert_eq!(found("compress"), ["Tar.gz (Compress)", "Zip (Compress)"]);
        assert_eq!(found("comp tar"), ["Tar.gz (Compress)"]);
        assert_eq!(found("op"), ["Open", "Properties"]);
        assert_eq!(found("nothing"), [""; 0]);
        // The letters that were looked for are lit, those of the menu it is in are not.
        let lit = |typed: &str| {
            let found = sample().find(typed, &[]);
            found.items[0].entry().unwrap().found.clone()
        };
        assert_eq!(lit("comp tar"), [0, 1, 2]);
        assert_eq!(lit("compress"), [0; 0]);
    }

    #[test]
    fn a_menu_with_nothing_to_choose_is_left_out() {
        let mut inner = Lines::new();
        inner
            .head("Nothing")
            .line(Item::act("Off").off_when(true), |_, _| {});
        let mut lines = Lines::new();
        lines.more("Empty", None, inner);
        assert!(lines.is_empty());
    }
}
