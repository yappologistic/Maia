//! Somebody who presses, clicks, types and resizes without a plan, while files change below the
//! window. Whatever they do, some things always hold.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};

use maia_base::the_bin;
use maia_config::Command;
use maia_testkit::{Dice, cases};

use super::Stage;
use crate::app::App;
use crate::panel::Panel;

const FILES: &[&str] = &[
    "a.txt",
    "b.txt",
    "c.md",
    "d.txt",
    "one/a.txt",
    "one/inner/e.txt",
    "two/",
    ".hid.txt",
];

/// Names that come and go, some of which are taken.
const NAMES: [&str; 8] = [
    "a.txt",
    "b.txt",
    "0.txt",
    "z.txt",
    "one/a.txt",
    "one/n.txt",
    "two/a.txt",
    "two/b.txt",
];

const FOLDERS: [&str; 4] = ["one", "two", "one/inner", "three"];

const KEYS: [&str; 30] = [
    "up",
    "down",
    "left",
    "right",
    "enter",
    "escape",
    "tab",
    "shift tab",
    "home",
    "end",
    "space",
    "shift down",
    "ctrl down",
    "ctrl a",
    "ctrl c",
    "ctrl x",
    "ctrl v",
    "ctrl z",
    "ctrl shift z",
    "delete",
    "f2",
    "alt left",
    "alt up",
    "ctrl t",
    "ctrl w",
    "ctrl f",
    "backspace",
    "menu",
    "a",
    "shift delete",
];

/// What nobody without a plan should do here: it ends the window, or writes in a file.
const NEVER: [Command; 2] = [Command::Quit, Command::EditInPreview];

/// One thing that is done.
#[derive(Clone, Debug)]
enum Step {
    Run(Command),
    Press(&'static str),
    /// The same before what came before it is over.
    Strike(&'static str),
    Write(String),
    /// What can be pressed, by its number among all that is on screen.
    Click(usize),
    RightClick(usize),
    /// One item goes to where another is.
    Carry(usize, usize),
    Size(f32, f32),
    /// Another program writes a file, and removes nothing: what is in the way gets another name.
    Comes(&'static str),
    /// Another program gives one the name of another, which gets its name.
    Swaps(&'static str, &'static str),
    /// Another program takes a file or a folder elsewhere.
    Leaves(&'static str),
}

impl Step {
    fn make(dice: &mut Dice) -> Self {
        match dice.below(20) {
            0..=4 => loop {
                let command = *dice.one_of(Command::ALL);
                if !NEVER.contains(&command) {
                    break Self::Run(command);
                }
            },
            5..=8 => Self::Press(dice.one_of(&KEYS)),
            9 | 10 => Self::Strike(dice.one_of(&KEYS)),
            11 => Self::Write(
                dice.one_of(&["a", "b", "zz", "one", "b.txt", "é"])
                    .to_string(),
            ),
            12..=14 => Self::Click(dice.below(200)),
            15 => Self::RightClick(dice.below(200)),
            16 => Self::Carry(dice.below(9), dice.below(9)),
            17 => {
                let (wide, high) = *dice.one_of(&[(1180.0, 760.0), (420.0, 320.0), (640.0, 480.0)]);
                Self::Size(wide, high)
            }
            18 => Self::Comes(dice.one_of(&NAMES)),
            _ => match dice.below(3) {
                0 => Self::Leaves(dice.one_of(&NAMES)),
                1 => Self::Leaves(dice.one_of(&FOLDERS)),
                _ => Self::Swaps(dice.one_of(&NAMES), dice.one_of(&NAMES)),
            },
        }
    }
}

/// The marks in all files below `folder`, and where each is. Every file has one of its own.
fn marks(folder: &Path) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(entry.path());
            } else if let Ok(text) = std::fs::read_to_string(entry.path())
                && text.starts_with("mark ")
            {
                found.insert(text, entry.path());
            }
        }
    }
    found
}

/// The window, and what is known of the files.
struct Play {
    stage: Stage,
    /// How many marks were given.
    given: usize,
    /// Those that were in a file and not deleted for good since.
    all: BTreeSet<String>,
}

impl Play {
    fn new() -> Self {
        let mut stage = Stage::prepared((1000.0, 700.0), FILES, |_| {});
        stage.app().engines.around.shell =
            maia_term::Program::new(stage.folder.path().join("tools/none"));
        let mut play = Self {
            stage,
            given: 0,
            all: BTreeSet::new(),
        };
        for name in FILES.iter().filter(|name| !name.ends_with('/')) {
            play.mark(name);
        }
        play.stage.rest();
        play
    }

    /// Writes a new file that has a mark of its own.
    fn mark(&mut self, name: &str) {
        self.given += 1;
        let mark = format!("mark {}", self.given);
        let path = self.stage.path(name);
        if path.parent().is_some_and(Path::is_dir) && !path.is_dir() {
            std::fs::write(path, &mark).unwrap();
            self.all.insert(mark);
        }
    }

    /// Puts what is at `name` out of the way, outside of the home folder.
    fn aside(&mut self, name: &str) {
        self.given += 1;
        let away = self.stage.folder.path().join(format!("away{}", self.given));
        let _ = std::fs::rename(self.stage.path(name), away);
    }

    /// The paths of what can be pressed.
    fn pressable(&self) -> Vec<String> {
        let elements = self.stage.window.elements();
        let can = elements.iter().filter(|el| {
            let is_part = matches!(
                el.role,
                "button"
                    | "option"
                    | "tab"
                    | "menuitem"
                    | "checkbox"
                    | "switch"
                    | "textbox"
                    | "radio"
                    | "link"
                    | "combobox"
                    | "treeitem"
                    | "row"
            );
            is_part && !el.exiting && !el.disabled && !el.inert && el.rect[2] > 0.0
        });
        can.map(|el| el.path.clone()).collect()
    }

    fn doing(&mut self, step: &Step) {
        let stage = &mut self.stage;
        match step {
            Step::Run(command) => stage.run(*command),
            Step::Press(keys) => stage.press(keys),
            Step::Strike(keys) => stage.strike(keys),
            Step::Write(text) => stage.write(text),
            Step::Click(at) | Step::RightClick(at) => {
                let all = self.pressable();
                let Some(path) = all.get(at % all.len().max(1)) else {
                    return;
                };
                let Some((x, y)) = self.stage.window.find(path) else {
                    return;
                };
                self.stage.window.pointer_move(x, y);
                if matches!(step, Step::Click(_)) {
                    self.stage.window.pointer_down(x, y);
                    self.stage.window.frame(super::FRAME);
                    self.stage.window.pointer_up(x, y);
                } else {
                    self.stage.window.secondary_down(x, y);
                    self.stage.window.secondary_up(x, y);
                }
                self.stage.rest();
            }
            Step::Carry(from, to) => {
                let all = self.pressable();
                let is_item = |path: &&String| {
                    let key = path.rsplit('/').next().unwrap_or_default();
                    crate::list::item_with_key(key).is_some()
                };
                let items: Vec<&String> = all.iter().filter(is_item).collect();
                let at = |n: usize| {
                    let path = items.get(n % items.len().max(1))?;
                    self.stage.window.find(path)
                };
                if let (Some(from), Some(to)) = (at(*from), at(*to)) {
                    self.stage.carry(from, to);
                }
            }
            Step::Size(wide, high) => {
                stage.window.set_viewport((*wide, *high), 1.0);
                stage.rest();
            }
            Step::Comes(name) => {
                self.aside(name);
                self.mark(name);
            }
            Step::Swaps(one, other) => {
                let (one, other) = (self.stage.path(one), self.stage.path(other));
                let between = self.stage.folder.path().join("between");
                if one != other && one.is_file() && other.is_file() {
                    std::fs::rename(&one, &between).unwrap();
                    std::fs::rename(&other, &one).unwrap();
                    std::fs::rename(&between, &other).unwrap();
                }
            }
            Step::Leaves(name) => self.aside(name),
        }
    }

    /// Does `step`, and says what does not hold then.
    fn step(&mut self, step: &Step, is_at_rest: bool) -> Result<(), String> {
        let before = marks(self.stage.folder.path());
        let is_asked = self.stage.shows("for good") || self.stage.shows("cannot be undone");
        let bin = self.stage.folder.path().join("trash");
        let is_free = self.stage.app().over.dialog.is_none()
            && self.stage.app().over.popup.is_none()
            && self.stage.app().tab().page.is_none();
        let chosen: HashSet<PathBuf> = self.stage.app().tab().targets().into_iter().collect();
        self.doing(step);
        let now = marks(self.stage.folder.path());
        if matches!(step, Step::Strike(_)) {
            return Ok(());
        }
        let is_delete = matches!(step, Step::Run(Command::Trash) | Step::Press("delete"));
        if is_delete && is_free && is_at_rest {
            for (mark, path) in &before {
                let is_gone = !path.starts_with(&bin)
                    && now.get(mark).is_some_and(|now| now.starts_with(&bin));
                let is_meant = path.ancestors().any(|path| chosen.contains(path));
                if is_gone && !is_meant {
                    return Err(format!("{} went to {}", path.display(), the_bin!()));
                }
            }
        }
        for mark in &self.all {
            if !now.contains_key(mark) && !is_asked {
                let was = before.get(mark);
                return Err(format!("{mark} is lost, which was at {was:?}"));
            }
        }
        self.all.retain(|mark| now.contains_key(mark));
        self.holds()
    }

    /// What has to be so whenever the window is at rest.
    fn holds(&mut self) -> Result<(), String> {
        let elements = self.stage.window.elements();
        let focused: Vec<_> = elements.iter().filter(|el| el.focused).collect();
        if focused.len() > 1 {
            return Err(format!("{} have the keyboard", focused.len()));
        }
        if let Some(it) = focused.first().filter(|el| el.exiting || el.inert) {
            return Err(format!("the keyboard is at {}, which is gone", it.path));
        }
        let app = self.stage.app();
        let modal = elements
            .iter()
            .find(|el| !el.exiting && matches!(el.role, "dialog" | "alertdialog"));
        // Menus and the letters of links lie over a dialog.
        if app.over.dialog.is_some()
            && app.over.popup.is_none()
            && app.input.hints.is_none()
            && let (Some(modal), Some(at)) = (modal, focused.first())
            && !at.path.starts_with(&modal.path)
        {
            return Err(format!(
                "the keyboard is at {}, below {}",
                at.path, modal.path
            ));
        }
        panels(app)?;
        self.agrees()
    }

    /// Whether lists say what is on the disk. News of it may take a moment.
    fn agrees(&mut self) -> Result<(), String> {
        let mut wrong = Ok(());
        for _ in 0..100 {
            wrong = listed(self.stage.app());
            if wrong.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.stage.rest();
        }
        wrong
    }

    /// Escape leads out of everything.
    fn leaves(&mut self) -> Result<(), String> {
        let mut last = "";
        for _ in 0..24 {
            let app = self.stage.app();
            let open = [
                ("a dialog", app.over.dialog.is_some()),
                ("a menu", app.over.popup.is_some()),
                ("a name", app.underway.rename.is_some()),
                ("the letters", app.input.hints.is_some()),
                ("the viewer", app.is_viewing()),
                ("a filter", !app.tab().filter.text.is_empty()),
            ];
            let Some((what, _)) = open.iter().find(|(_, is_open)| *is_open) else {
                return Ok(());
            };
            last = what;
            self.stage.press("escape");
        }
        let elements = self.stage.window.elements();
        let said: Vec<_> = elements.iter().filter_map(|el| el.text.clone()).collect();
        Err(format!("Escape does not lead out of {last}: {said:?}"))
    }
}

/// Whether panels, tabs and what is chosen in them are well formed.
fn panels(app: &App) -> Result<(), String> {
    let mut wrong = String::new();
    let leaves = app.panels.tree.leaves();
    let known: Vec<u64> = app.panels.iter().map(|panel| panel.id).collect();
    let mut ids = HashSet::new();
    if leaves.len() != known.len() || leaves.iter().any(|id| !known.contains(id)) {
        write!(wrong, "panels {leaves:?} are drawn of {known:?}; ").unwrap();
    }
    if !known.contains(&app.panels.active()) {
        write!(wrong, "no panel has the keyboard; ").unwrap();
    }
    if !app.layout().is_some_and(|layout| layout.is_whole()) {
        write!(wrong, "the layout is not whole; ").unwrap();
    }
    for panel in app.panels.iter() {
        if panel.front() >= panel.tabs().len() {
            write!(wrong, "no tab is in front; ").unwrap();
        }
        for tab in panel.tabs() {
            if !ids.insert(tab.id) || !ids.insert(panel.id) && panel.tabs().len() == 1 {
                write!(wrong, "two have the number {}; ", tab.id).unwrap();
            }
            let is_there = |id: u32| tab.view.has(id) && tab.item(id).is_some();
            if tab.choice.marks.iter().any(|id| !is_there(id)) {
                write!(wrong, "something is chosen that is not listed; ").unwrap();
            }
            if tab.choice.cursor.is_some_and(|id| !is_there(id)) {
                write!(wrong, "the keyboard is at what is not listed; ").unwrap();
            }
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong) }
}

/// Whether the lists in sight have what is in their folders.
fn listed(app: &App) -> Result<(), String> {
    for tab in app.panels.iter().map(Panel::tab) {
        if !tab.is_real() || tab.flat || tab.smart.is_some() || tab.hides_list() {
            continue;
        }
        let there: BTreeSet<_> = match std::fs::read_dir(&tab.path) {
            Ok(entries) => entries.flatten().map(|entry| entry.path()).collect(),
            Err(why) if tab.trouble.is_none() => {
                return Err(format!("{} is shown: {why}", tab.path.display()));
            }
            Err(_) => continue,
        };
        let known = (0..tab.listing.end()).filter_map(|id| tab.path_of(id));
        let known: BTreeSet<_> = known
            .filter(|path| path.parent() == Some(&tab.path))
            .collect();
        if there != known {
            return Err(format!("listed are {known:?} and there are {there:?}"));
        }
    }
    Ok(())
}

/// Does all of `steps`; says which one what was wrong with.
fn play(steps: &[Step]) -> Result<(), String> {
    let mut play = Play::new();
    let mut is_at_rest = true;
    for (at, step) in steps.iter().enumerate() {
        play.step(step, is_at_rest)
            .map_err(|why| format!("after step {at}: {why}"))?;
        is_at_rest = !matches!(
            step,
            Step::Strike(_) | Step::Comes(_) | Step::Swaps(..) | Step::Leaves(_)
        );
    }
    play.stage.rest();
    play.holds()?;
    play.leaves()
}

/// The same, where a panic is one more thing that is wrong.
fn wrong_with(steps: &[Step]) -> Option<String> {
    thread_local!(static DONE: RefCell<Option<Result<(), String>>> = const { RefCell::new(None) });
    match catch_unwind(AssertUnwindSafe(|| DONE.set(Some(play(steps))))) {
        Ok(()) => DONE.take()?.err(),
        Err(panic) => Some(
            panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| Some((*panic.downcast_ref::<&str>()?).to_owned()))
                .unwrap_or_else(|| resume_unwind(panic)),
        ),
    }
}

/// Leaves out of `steps` what is not needed for something to be wrong.
fn fewest(mut steps: Vec<Step>, mut why: String) -> (Vec<Step>, String) {
    let mut many = steps.len().div_ceil(2);
    while many > 0 {
        let mut at = 0;
        while at < steps.len() {
            let mut fewer = steps.clone();
            fewer.drain(at..(at + many).min(fewer.len()));
            match wrong_with(&fewer) {
                Some(still) => (steps, why) = (fewer, still),
                None => at += many,
            }
        }
        many /= 2;
    }
    (steps, why)
}

#[test]
fn whatever_is_done_nothing_is_lost_and_what_is_shown_is_so() {
    cases(8, |dice| {
        let steps: Vec<Step> = (0..14).map(|_| Step::make(dice)).collect();
        if let Some(why) = wrong_with(&steps) {
            let (steps, why) = fewest(steps, why);
            panic!("{why}\nby {steps:#?}");
        }
    });
}
