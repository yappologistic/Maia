//! What is pointed at is what is acted on, whatever comes, goes and changes its name in the folder
//! between a press and what follows.

use std::collections::BTreeMap;
use std::path::PathBuf;

use maia_config::Command;
use maia_testkit::{Dice, cases};

use super::Stage;

const FILES: [&str; 6] = ["b.txt", "d.txt", "f.txt", "h.txt", "k.txt", "m.txt"];

/// Not the stack, in which one lies over the others.
const VIEWS: [Command; 6] = [
    Command::ViewDetails,
    Command::ViewTree,
    Command::ViewList,
    Command::ViewMedium,
    Command::ViewLarge,
    Command::ViewColumns,
];

/// What is done to the file.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Trash,
    ForGood,
    Rename,
    Cut,
    Menu,
    MenuRename,
    Carry,
}

const ACTS: [Act; 7] = [
    Act::Trash,
    Act::ForGood,
    Act::Rename,
    Act::Cut,
    Act::Menu,
    Act::MenuRename,
    Act::Carry,
];

/// A folder in which others are at work, too.
struct Shared {
    stage: Stage,
    /// Where each of the other files has to be, by what is in it.
    others: BTreeMap<String, PathBuf>,
    /// The one that is pointed at.
    meant: &'static str,
    count: usize,
    /// Whether nobody else does anything.
    is_calm: bool,
    log: Vec<String>,
}

impl Shared {
    fn new(meant: &'static str, view: Command, is_calm: bool) -> Self {
        let mut files = FILES.to_vec();
        files.push("into/");
        let mut stage = Stage::new(&files);
        stage.run(view);
        let others = FILES.iter().filter(|name| **name != meant);
        let others = others.map(|name| ((*name).to_owned(), stage.path(name)));
        Self {
            others: others.collect(),
            stage,
            meant,
            count: 0,
            is_calm,
            log: vec![format!("{view:?} {meant}")],
        }
    }

    /// Others change what is in the folder, and the window has heard of it or not.
    fn change(&mut self, dice: &mut Dice) {
        if self.is_calm {
            return;
        }
        for _ in 0..dice.below(3) {
            self.count += 1;
            let mark = self.count;
            let names: Vec<String> = self.others.keys().cloned().collect();
            let one = dice.one_of(&names).clone();
            let what = dice.below(5);
            self.log.push(format!("change {what} of {one}"));
            match what {
                0 | 1 => {
                    let start = dice.one_of(&["0", "e", "z"]);
                    let path = self.stage.path(&format!("{start}{mark}.txt"));
                    std::fs::write(&path, format!("new{mark}")).unwrap();
                    self.others.insert(format!("new{mark}"), path);
                }
                2 => std::fs::create_dir(self.stage.path(&format!("a{mark}"))).unwrap(),
                3 => {
                    let path = self.others.remove(&one).unwrap();
                    let away = self.stage.folder.path().join(format!("away{mark}"));
                    std::fs::rename(path, away).unwrap();
                }
                _ => {
                    let other = dice.one_of(&names).clone();
                    if one != other {
                        let paths = [&one, &other].map(|name| self.others[name].clone());
                        let between = self.stage.folder.path().join("between");
                        std::fs::rename(&paths[0], &between).unwrap();
                        std::fs::rename(&paths[1], &paths[0]).unwrap();
                        std::fs::rename(&between, &paths[1]).unwrap();
                        let [first, second] = paths;
                        self.others.insert(one, second);
                        self.others.insert(other, first);
                    }
                }
            }
        }
        let waits = dice.below(3);
        self.log.push(format!("waits {waits}"));
        match waits {
            0 => {}
            1 => _ = self.stage.window.frame(super::FRAME),
            _ => {
                std::thread::sleep(std::time::Duration::from_millis(3));
                self.stage.rest();
            }
        }
    }

    fn press(&mut self) -> (f32, f32) {
        let (x, y) = self.stage.at(&self.stage.item(self.meant));
        self.stage.window.pointer_move(x, y);
        (x, y)
    }

    fn act(&mut self, act: Act, dice: &mut Dice) {
        let (x, y) = self.press();
        match act {
            Act::Menu | Act::MenuRename => {
                self.stage.window.secondary_down(x, y);
                self.stage.window.frame(super::FRAME);
                self.stage.window.secondary_up(x, y);
                self.stage.window.frame(super::FRAME);
            }
            Act::Carry => {
                self.stage.window.pointer_down(x, y);
                self.stage.window.frame(super::FRAME);
                self.change(dice);
                self.stage.window.pointer_move(x + 6.0, y + 6.0);
                self.stage.window.frame(super::FRAME);
                self.change(dice);
                if let Some(to) = self.stage.window.find(&self.stage.item("into")) {
                    self.stage.window.pointer_move(to.0, to.1);
                    self.stage.window.frame(super::FRAME);
                    self.change(dice);
                    self.stage.window.pointer_up(to.0, to.1);
                    self.stage.window.frame(super::FRAME);
                }
            }
            _ => {
                self.stage.window.pointer_down(x, y);
                self.stage.window.frame(super::FRAME);
                self.change(dice);
                self.stage.window.pointer_up(x, y);
                self.stage.window.frame(super::FRAME);
            }
        }
        self.change(dice);
        match act {
            Act::Trash => self.stage.press("delete"),
            Act::Menu => self.stage.run(Command::Trash),
            Act::ForGood => {
                self.stage.press("shift delete");
                self.change(dice);
                if self.stage.app().over.dialog.is_some() {
                    self.stage.click("ask/0");
                }
            }
            Act::Rename | Act::MenuRename => {
                if act == Act::Rename {
                    self.stage.press("f2");
                } else {
                    self.stage.run(Command::Rename);
                }
                self.change(dice);
                self.stage.write("own");
                self.change(dice);
                self.stage.press("enter");
            }
            Act::Cut => {
                self.stage.press("ctrl x");
                self.change(dice);
                self.stage.go("into");
                self.stage.press("ctrl v");
            }
            Act::Carry => {}
        }
    }

    /// Where a file with these contents is, out of the trash.
    fn found(&self, contents: &str) -> Option<PathBuf> {
        let mut folders = vec![self.stage.path("")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if std::fs::read_to_string(&path).is_ok_and(|text| text == contents) {
                    return Some(path);
                }
            }
        }
        None
    }

    fn is_done(&self, act: Act) -> bool {
        let now = self.found(self.meant);
        let Some(now) = now else {
            return matches!(act, Act::Trash | Act::Menu | Act::ForGood);
        };
        match act {
            Act::Trash | Act::Menu | Act::ForGood => false,
            Act::Rename | Act::MenuRename => now == self.stage.path("own.txt"),
            Act::Cut => now == self.stage.path("into").join(self.meant),
            Act::Carry => now.parent() != self.stage.path(self.meant).parent(),
        }
    }
}

#[test]
fn what_is_pointed_at_is_what_is_acted_on() {
    cases(20, |dice| {
        let act = *dice.one_of(&ACTS);
        let mut shared = Shared::new(dice.one_of(&FILES), *dice.one_of(&VIEWS), dice.once_in(8));
        shared.act(act, dice);
        for _ in 0..100 {
            if shared.is_done(act) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            shared.stage.rest();
        }
        let log = &shared.log;
        for (contents, path) in &shared.others {
            let now = shared.found(contents);
            assert_eq!(now.as_ref(), Some(path), "{act:?} of another file: {log:?}");
        }
        // Where the folder went from below the pointer, a drag may end nowhere.
        let is_done = shared.is_done(act);
        let is_there = shared.found(shared.meant) == Some(shared.stage.path(shared.meant));
        assert!(
            is_done || act == Act::Carry && is_there,
            "no {act:?}: {log:?}"
        );
    });
}
