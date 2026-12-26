//! Who may read, write and run the items, and whose they are.

use std::path::PathBuf;

use maia_base::people;
use maia_base::say;
use maia_ops::Task;
use maia_ops::permissions::Change;
use maia_ui::{Look, Select, check, line, mono, style, words};
use rune::{El, Tx};

use super::facts::Item;
use super::{Properties, SIDE};
use crate::app::App;
use crate::dialog::News;

/// The width of the column of a right.
const COLUMN: f32 = 72.0;

const PEOPLE: [(&str, u32); 3] = [("Owner", 6), ("Group", 3), ("Others", 0)];
const RIGHTS: [(&str, u32); 3] = [("Read", 4), ("Write", 2), ("Run", 1)];

/// The bits beside those, by what they do.
const SPECIAL: [(&str, u32, &str); 3] = [
    (
        "Run as its owner",
        0o4000,
        "Whoever runs it has the rights of its owner",
    ),
    (
        "Run as its group",
        0o2000,
        "Whoever runs it has the rights of its group. What is new in a folder gets its group",
    ),
    (
        "Only owners delete",
        0o1000,
        "In a folder, only the owner of a file may delete or rename it",
    ),
];

/// Whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Owner,
    Group,
}

/// What is to be changed.
#[derive(Default)]
pub struct Rights {
    change: Change,
    /// Everything in the folders as well.
    deep: bool,
    /// The list that is open.
    open: Option<Whose>,
}

/// How a bit is in `items`: on, off, or on in some.
fn now(items: &[Item], bit: u32) -> Option<bool> {
    let on = items
        .iter()
        .filter(|item| item.owned.mode & bit != 0)
        .count();
    (on == 0 || on == items.len()).then_some(on > 0)
}

/// The one value of all `items`.
fn same(items: &[Item], of: impl Fn(&Item) -> u32) -> Option<u32> {
    let first = items.first().map(&of)?;
    items.iter().all(|item| of(item) == first).then_some(first)
}

impl Rights {
    /// Whether anything is to be changed.
    pub fn is_changed(&self) -> bool {
        !self.change.is_empty()
    }

    /// How a bit will be.
    fn will(&self, items: &[Item], bit: u32) -> Option<bool> {
        if self.change.set & bit != 0 {
            Some(true)
        } else if self.change.clear & bit != 0 {
            Some(false)
        } else {
            now(items, bit)
        }
    }

    /// Turns a bit on or off for all of them.
    fn turn(&mut self, items: &[Item], bit: u32) {
        let on = !self.will(items, bit).unwrap_or(false);
        self.change.set &= !bit;
        self.change.clear &= !bit;
        // Only what is not so already is a change.
        if now(items, bit) == Some(on) {
            return;
        }
        if on {
            self.change.set |= bit;
        } else {
            self.change.clear |= bit;
        }
    }

    /// Starts the change.
    pub fn apply(&mut self, app: &mut App, paths: Vec<PathBuf>) {
        let change = std::mem::take(&mut self.change);
        if change.is_empty() {
            return;
        }
        let what = super::super::common::what(&paths);
        let deep = std::mem::take(&mut self.deep);
        let done = format!("Changed the permissions of {what}");
        app.start(
            Task::Permissions {
                paths,
                change,
                deep,
            },
            Some(done),
        );
    }

    /// The part of the dialog.
    pub fn view(&self, app: &App, items: &[Item]) -> El {
        let look = &app.look;
        let c = &look.colors;
        let folders = items.iter().any(|item| item.folder);
        let head = rune::row()
            .w_full()
            .child(line("Permissions", style::SECTION, c.ink).w(SIDE + 12.0))
            .children(RIGHTS.map(|(name, _)| {
                rune::row()
                    .w(COLUMN)
                    .justify_center()
                    .child(line(name, style::META, c.quiet))
            }));
        let people = PEOPLE.map(|(who, shift)| self.person(look, items, who, shift, folders));
        let deep = folders.then(|| self.deep_row(look, items));
        rune::col()
            .w_full()
            .gap(8.0)
            .child(head)
            .child(rune::col().w_full().children(people))
            .children(self.written(look, items))
            .child(self.special(look, items))
            .child(self.whose(app, items))
            .children(deep)
    }

    fn person(&self, look: &Look, items: &[Item], who: &str, shift: u32, folders: bool) -> El {
        let c = &look.colors;
        let cells = RIGHTS.map(|(right, bit)| {
            let bit = bit << shift;
            let will = self.will(items, bit);
            let on = will == Some(true);
            let does = match (right, folders) {
                ("Write", true) => "May add, rename and delete what is in it",
                ("Run", true) => "May open the folder",
                ("Read", _) => "May read it",
                ("Write", _) => "May change it",
                _ => "May run it as a program",
            };
            let cell = rune::row()
                .key(format!("properties/{who}/{right}").to_lowercase())
                .size(COLUMN, 28.0)
                .center()
                .radius(look.corner(style::CONTROL))
                .role("checkbox")
                .checked(on)
                .child(check(look, on, will.is_none()));
            look.told(look.answers(cell, None), does, &[])
                .label(format!("{who}: {}", right.to_lowercase()))
                .on_press(move |app: &mut App, _: &mut Tx| turn(app, bit))
        });
        rune::row()
            .w_full()
            .items_center()
            .child(line(who, style::TEXT, c.quiet).w(SIDE + 12.0))
            .children(cells)
    }

    /// The mode of one item as it will be: "0644", and in letters.
    fn written(&self, look: &Look, items: &[Item]) -> Option<El> {
        let [one] = items else { return None };
        let mode = self.change.mode(one.owned.mode, false);
        let words = format!("{mode:04o}  {}", say::mode(mode, one.folder));
        let row = rune::row()
            .w_full()
            .items_center()
            .child(line("Written", style::TEXT, look.colors.quiet).w(SIDE + 12.0))
            .child(mono(look, words));
        Some(row)
    }

    fn special(&self, look: &Look, items: &[Item]) -> El {
        let c = &look.colors;
        let marks = SPECIAL.map(|(name, bit, does)| {
            let will = self.will(items, bit);
            let on = will == Some(true);
            let mark = rune::row()
                .key(format!("properties/special/{bit:o}"))
                .h(28.0)
                .px(6.0)
                .gap(8.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .role("checkbox")
                .checked(on)
                .child(check(look, on, will.is_none()))
                .child(line(name, style::TEXT, c.ink));
            look.told(look.answers(mark, None), does, &[])
                .label(name)
                .on_press(move |app: &mut App, _: &mut Tx| turn(app, bit))
        });
        rune::row()
            .w_full()
            .flex_wrap()
            .gap(4.0)
            .ml(-6.0)
            .children(marks)
    }

    /// Whose they are, to be given to others.
    fn whose(&self, app: &App, items: &[Item]) -> El {
        let look = &app.look;
        let list = |whose: Whose| {
            let (label, beside, key, all, new, old) = match whose {
                Whose::Owner => (
                    "Owner",
                    SIDE,
                    "properties/owner",
                    people::users(),
                    self.change.owner,
                    same(items, |item| item.owned.owner),
                ),
                Whose::Group => (
                    "Group",
                    0.0,
                    "properties/group",
                    people::groups(),
                    self.change.group,
                    same(items, |item| item.owned.group),
                ),
            };
            let id = new.or(old);
            let at = all.iter().position(|(known, _)| Some(*known) == id);
            let mut names: Vec<String> = all.iter().map(|(_, name)| name.clone()).collect();
            // One that this computer has no name for, or as many as there are items.
            let other = at.is_none().then(|| {
                names.push(id.map_or_else(|| "Several".into(), |id| id.to_string()));
                names.len() - 1
            });
            let select = Select::new(look, key, label, names, at.or(other))
                .open(self.open == Some(whose))
                .width(130.0)
                .el(
                    move |app: &mut App, open| {
                        in_rights(app, |it, _| it.open = open.then_some(whose));
                    },
                    move |app: &mut App, at, _| {
                        let Some((id, _)) = all.get(at) else { return };
                        let id = Some(*id).filter(|id| Some(*id) != old);
                        in_rights(app, |it, _| match whose {
                            Whose::Owner => it.change.owner = id,
                            Whose::Group => it.change.group = id,
                        });
                    },
                );
            rune::row()
                .gap(12.0)
                .items_center()
                .child(line(label, style::TEXT, look.colors.quiet).min_w(beside))
                .child(select)
        };
        rune::row()
            .w_full()
            .flex_wrap()
            .gap(16.0)
            .items_center()
            .child(list(Whose::Owner))
            .child(list(Whose::Group))
    }

    fn deep_row(&self, look: &Look, items: &[Item]) -> El {
        let c = &look.colors;
        let label = if items.len() == 1 {
            "Change everything in the folder too"
        } else {
            "Change everything in the folders too"
        };
        let row = rune::row()
            .key("properties/deep")
            .h(28.0)
            .px(6.0)
            .ml(-6.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("checkbox")
            .label(label)
            .checked(self.deep)
            .child(check(look, self.deep, false))
            .child(line(label, style::TEXT, c.ink));
        let row = look
            .answers(row, None)
            .on_press(|app: &mut App, _: &mut Tx| {
                in_rights(app, |it, _| it.deep = !it.deep);
            });
        let runs = self.deep && self.change.set & 0o111 != 0;
        let note = "Files in it may be run only where somebody could run them before.";
        rune::col()
            .w_full()
            .child(row)
            .children(runs.then(|| words(note, style::META, c.quiet)))
    }
}

fn in_rights(app: &mut App, change: impl FnOnce(&mut Rights, &[Item])) {
    app.in_dialog(|it: &mut Properties, _| {
        if let Some(facts) = &it.facts {
            change(&mut it.rights, &facts.items);
        }
        News::Some
    });
}

fn turn(app: &mut App, bit: u32) {
    in_rights(app, |it, items| it.turn(items, bit));
}
