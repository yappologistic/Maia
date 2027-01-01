//! The menus at the top of the screen, where the system has them. They hold nearly every command,
//! so that one can find what there is, and say for each whether it can be used now, whether it is
//! on, and by which keys it is had.

mod plan;

use maia_base::can;
use maia_config::Command;
use maia_config::keys::{Chord, Input, Key};
use rune::{MenuItem, Shortcut, Tx, WakeKey};

use self::plan::{Entry, MENUS, OWN};
use crate::app::App;

/// Wakes the window to look at what the menus say.
const WAKE: WakeKey = WakeKey::new(9);
/// Seconds between two looks at what the menus say. They are seen when one is opened, and nobody
/// opens one that soon after what changed it.
const APART: f64 = 0.2;

/// What the menus say at the moment.
#[derive(Debug, Default)]
pub struct MenuBar {
    shown: Vec<(&'static str, Vec<Line>)>,
    /// Whether the window has the whole screen.
    pub(crate) is_full: bool,
    /// From when on they are looked at again.
    next: f64,
}

/// A line of a menu as it is shown.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    Rule,
    Menu(&'static str, Vec<Line>),
    Item(Item),
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    does: Does,
    title: String,
    keys: Option<Shortcut>,
    can: bool,
    /// Whether there is a check before it, for what can have one.
    on: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    Run(Command),
    FullScreen,
}

/// Gives `window` its first menus, before there is anything to say about them.
pub fn menus(window: rune::App<App>) -> rune::App<App> {
    if !can::MENU_BAR {
        return window;
    }
    above().into_iter().fold(window, rune::App::menu_item)
}

/// What stands first in the menu with Maia's name. The system puts a line below the first.
fn above() -> [MenuItem<App>; 2] {
    let about = MenuItem::about(Command::About.info().title, |app: &mut App, tx| {
        app.run_from_above(Command::About, tx);
    });
    let settings = MenuItem::new("Settings…", |app: &mut App, tx| {
        app.run_from_above(Command::Options, tx);
    });
    [about, settings.id(Command::Options.info().id)]
}

impl App {
    /// Tells the system what the menus say now, when that is something else than before.
    pub(crate) fn poll_menu_bar(&mut self, clock: f64, tx: &mut Tx) {
        if !can::MENU_BAR {
            return;
        }
        if clock < self.menu_bar.next {
            tx.wake_at_key(WAKE, self.menu_bar.next);
            return;
        }
        self.menu_bar.next = clock + APART;
        let Some(window) = self.requests.window.get() else {
            return;
        };
        let now = self.menus_at_once();
        if now == self.menu_bar.shown {
            return;
        }
        // Without them the window has all of it too, and the next change tries again.
        if window.set_menu(self.items_of(&now)).is_ok() {
            self.menu_bar.shown = now;
        }
    }

    /// Whether anything in the menus can be reached: nothing can behind a question or a picture, by
    /// the keys neither.
    fn is_free_above(&self) -> bool {
        !self.is_asking() && !self.is_viewing()
    }

    /// Does `command` for an item of a menu. The system may still offer what was there before a
    /// question came up, and then it is not done.
    fn run_from_above(&mut self, command: Command, tx: &mut Tx) {
        if self.is_free_above() {
            self.run(command, tx);
        }
    }

    /// The same as [`Self::menus_now`], in which dozens of commands ask for what is chosen. With
    /// thousands of files that took longer than a frame, several times a second.
    fn menus_at_once(&self) -> Vec<(&'static str, Vec<Line>)> {
        let tab = self.tab();
        tab.choice.held(&tab.view, || self.menus_now())
    }

    /// Every menu with its lines as they are now, the one with Maia's name first.
    fn menus_now(&self) -> Vec<(&'static str, Vec<Line>)> {
        let mut taken = Vec::new();
        let own = ("", self.lines_of(OWN, &mut taken));
        let others = MENUS
            .iter()
            .map(|(name, entries)| (*name, self.lines_of(entries, &mut taken)));
        std::iter::once(own).chain(others).collect()
    }

    /// The lines of `entries`. Keys that an item before has are in `taken`.
    fn lines_of(&self, entries: &[Entry], taken: &mut Vec<Shortcut>) -> Vec<Line> {
        let is_free = self.is_free_above();
        let mut lines = Vec::with_capacity(entries.len());
        for entry in entries {
            let (command, title) = match *entry {
                Entry::Rule => {
                    lines.push(Line::Rule);
                    continue;
                }
                Entry::More(name, inner) => {
                    lines.push(Line::Menu(name, self.lines_of(inner, taken)));
                    continue;
                }
                Entry::FullScreen => {
                    let verb = if self.menu_bar.is_full {
                        "Exit"
                    } else {
                        "Enter"
                    };
                    lines.push(Line::Item(Item {
                        does: Does::FullScreen,
                        title: format!("{verb} Full Screen"),
                        keys: "ctrl+super+f".parse().ok(),
                        can: true,
                        on: None,
                    }));
                    continue;
                }
                Entry::Do(command) => (command, command.info().title.to_owned()),
                Entry::As(command, name) => (command, self.word_of(command, name).to_owned()),
                Entry::Either(command, [off, on]) => {
                    let is_on = self.is_on(command) == Some(true);
                    (command, String::from(if is_on { on } else { off }))
                }
            };
            if !command.is_here() {
                continue;
            }
            let keys = self.keymap.bindings(command).iter();
            let keys = keys
                .filter_map(|binding| <[Chord; 1]>::try_from(binding.as_slice()).ok())
                .find_map(|[chord]| equivalent(chord))
                .filter(|keys| !taken.contains(keys));
            taken.extend(keys.clone());
            let says_it = matches!(entry, Entry::Either(..));
            lines.push(Line::Item(Item {
                does: Does::Run(command),
                title,
                keys,
                can: is_free && self.can(command),
                on: self.is_on(command).filter(|_| !says_it),
            }));
        }
        lines
    }

    /// The same for the system.
    fn items_of(&self, menus: &[(&'static str, Vec<Line>)]) -> Vec<MenuItem<Self>> {
        let [about, mut settings] = above();
        let own = self.keymap.first(Command::Options);
        if let Some(keys) = own.and_then(|own| match own[..] {
            [chord] => equivalent(chord),
            _ => None,
        }) {
            settings = settings.key_equivalent(keys).keys_first();
        }
        let is_free = self.is_free_above();
        let mut items = vec![about.enabled(is_free), settings.enabled(is_free)];
        for (name, lines) in menus {
            let inner = lines.iter().map(made);
            if name.is_empty() {
                items.extend(inner);
            } else {
                items.extend(inner.map(|item| item.menu(*name)));
            }
        }
        items
    }
}

fn made(line: &Line) -> MenuItem<App> {
    let item = match line {
        Line::Rule => return MenuItem::separator(),
        Line::Menu(name, inner) => return MenuItem::submenu(*name, inner.iter().map(made)),
        Line::Item(item) => item,
    };
    let made = match item.does {
        Does::FullScreen => {
            let item = MenuItem::new(&item.title, |_: &mut App, tx| tx.toggle_full_screen());
            item.id("full_screen")
        }
        Does::Run(command) => {
            let id = command.info().id;
            MenuItem::with_action(&item.title, move |app: &mut App, tx| {
                app.run_from_above(command, tx);
            })
            .id(id)
        }
    };
    let made = made.enabled(item.can);
    let made = match item.on {
        Some(on) => made.checked(on),
        None => made,
    };
    match &item.keys {
        // The window hears of its keys first: a field, a question or the terminal may want them.
        Some(keys) => made.key_equivalent(keys.clone()).keys_first(),
        None => made,
    }
}

/// `chord` as the system writes it beside an item. `None` for a key by itself, which means
/// something only where the keyboard is, and for what it cannot write.
fn equivalent(chord: Chord) -> Option<Shortcut> {
    let Input::Key(key) = chord.input else {
        return None;
    };
    if !chord.ctrl && !chord.control {
        return None;
    }
    let name = match key {
        Key::Letter(letter) => match letter {
            '`' => "backquote".into(),
            '=' => "equal".into(),
            '-' => "minus".into(),
            ',' => "comma".into(),
            '.' => "period".into(),
            '/' => "slash".into(),
            '\'' => "quote".into(),
            ';' => "semicolon".into(),
            '\\' => "backslash".into(),
            '[' => "bracketleft".into(),
            ']' => "bracketright".into(),
            letter if letter.is_ascii_alphanumeric() => String::from(letter),
            _ => return None,
        },
        Key::Named(name) => name.to_lowercase(),
        Key::Function(number) => format!("f{number}"),
    };
    let held = [
        (chord.control, "ctrl+"),
        (chord.alt, "alt+"),
        (chord.shift, "shift+"),
        (chord.ctrl, "super+"),
    ];
    let held = held.iter().filter(|(on, _)| *on).map(|(_, name)| *name);
    let text: String = held.chain([name.as_str()]).collect();
    text.parse().ok()
}

#[cfg(test)]
mod tests;
