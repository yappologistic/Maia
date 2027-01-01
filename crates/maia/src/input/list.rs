//! What keys do over the list: they move through it, or are the letters of a name.

use maia_config::keys::CONTROL_APART;
use maia_config::settings::CharKeyAction;
use rune::{Key, KeyEvent, Tx};

use crate::app::App;
use crate::keys;
use crate::list::{Laid, Mode, lay};
use crate::tab::{Glance, Reach, Step, Tab};
use crate::views::stack;

/// Seconds within which letters typed over the list belong to one name.
const TYPING: f64 = 0.9;

/// Letters typed over the list to go to a name.
#[derive(Debug, Default)]
pub struct Typing {
    text: String,
    at: f64,
}

impl App {
    /// The keys that move through the list.
    pub(super) fn list_key(&mut self, event: &KeyEvent) -> bool {
        let mods = event.mods;
        let side = matches!(event.key, Key::Left | Key::Right);
        // On a Mac Option does what Shift does with a folder of the tree.
        let is_deep = self.look.is_mac() && side && self.tab().mode() == Mode::Tree;
        // There Command with the arrows leads up to the folder around and down into the chosen one,
        // so the keyboard goes on without choosing by Option and Shift.
        let is_along = matches!(event.key, Key::Up | Key::Down);
        let has_mac_keys = (CONTROL_APART || self.look.is_mac()) && is_along;
        if has_mac_keys && mods.cmd && !mods.shift {
            return false;
        }
        let only_moves = has_mac_keys && mods.alt && mods.shift;
        if mods.alt && !is_deep && !only_moves {
            return false;
        }
        let id = self.panels.active();
        let panel = self.panels.now_mut();
        let ([wide, high], under) = (panel.room, panel.under(&self.look));
        let (room, tab) = ([wide, high - under], panel.tab_mut());
        match (&event.key, tab.mode()) {
            (side @ (Key::Left | Key::Right), Mode::Tree) => {
                return self.tree_key(*side == Key::Right, mods.shift || mods.alt);
            }
            (side @ (Key::Left | Key::Right), Mode::Columns) => {
                self.column_step(*side == Key::Right);
                return true;
            }
            _ => {}
        }
        let laid = lay(tab, &self.look, room);
        let Some(step) = step_of(&event.key, tab, &laid, room) else {
            return false;
        };
        let reach = match (mods.shift, mods.cmd) {
            _ if only_moves => Reach::Keep,
            (true, _) => Reach::Run,
            (false, true) => Reach::Keep,
            (false, false) => Reach::One,
        };
        tab.step(step, reach);
        self.choice_moved(id);
        true
    }

    /// Left and Right in the tree: a folder opens, then the keyboard goes into it; it closes,
    /// then the keyboard goes to the folder it is in. With Shift all below it opens or closes.
    fn tree_key(&mut self, open: bool, all: bool) -> bool {
        if self.first_was_hidden() {
            return true;
        }
        let id = self.panels.active();
        let tab = self.tab();
        let Some(at) = tab.at() else {
            return false;
        };
        let (Some(item), Some(path)) = (tab.item(at), tab.path_of(at)) else {
            return false;
        };
        let is_open = tab.open.contains(&path);
        if item.is_folder() && all {
            self.unfold_all(id, &path, open);
        } else if item.is_folder() && is_open != open {
            self.unfold(id, &path, open);
        } else if open {
            if item.is_folder() {
                self.tab_mut().step(Step::By(1), Reach::One);
            }
        } else if let Some(above) = path.parent().filter(|above| *above != tab.path) {
            let above = above.to_path_buf();
            self.tab_mut().choose_path(&above);
        }
        self.tab_mut().glance = Some(Glance::Cursor);
        true
    }

    /// A key that means nothing else: Escape, or a letter over the list.
    pub(super) fn typed(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        if event.key == Key::Escape {
            return self.step_back(tx);
        }
        let Key::Text(typed) = &event.key else {
            return false;
        };
        if !keys::types(event.mods) || typed.trim().is_empty() {
            return false;
        }
        if self.sidebar.open && self.sidebar.is_pointed {
            self.type_over_side(typed, tx);
            return true;
        }
        if !self.lists_keys() {
            return false;
        }
        if self.settings.char_key_action != CharKeyAction::Jump {
            self.underway.filtering = Some(id);
            let Some(tab) = self.tab_of_mut(id) else {
                return false;
            };
            // Letters that come before the field has the keyboard go on from there.
            let text = format!("{}{typed}", tab.filter.text);
            tab.set_filter(&text);
            tx.focus_when_shown(crate::chrome::filter_key(id), false);
            return true;
        }
        let now = tx.clock();
        if now - self.input.typing.at > TYPING {
            self.input.typing.text.clear();
        }
        self.input.typing.at = now;
        self.input.typing.text.push_str(&typed.to_lowercase());
        // Not `tab_mut`: the letters are lent to it.
        let tab = self.panels.now_mut().tab_mut();
        tab.jump_to(&self.input.typing.text);
        true
    }
}

/// How far `key` goes in the list of `tab`, which is `laid` out in `room`.
fn step_of(key: &Key, tab: &Tab, laid: &Laid, room: [f32; 2]) -> Option<Step> {
    let mode = tab.mode();
    // Along the lines of the list, and across them.
    let (along, across) = if laid.along {
        ([Key::Left, Key::Right], [Key::Up, Key::Down])
    } else {
        ([Key::Up, Key::Down], [Key::Left, Key::Right])
    };
    let page = {
        let long = if laid.along { room[0] } else { room[1] };
        ((long / laid.sizes.high) as isize - 1).max(1)
    };
    let by_lines = |lines: isize| {
        let here = tab.choice.cursor.and_then(|id| tab.view.place(id));
        here.map_or(Step::By(lines.signum()), |here| {
            let there = laid.flow.vertically(here, lines);
            Step::By(there.cast_signed() - here.cast_signed())
        })
    };
    Some(match key {
        Key::Home => Step::First,
        Key::End => Step::Last,
        Key::Up | Key::Left if mode == Mode::Stack => Step::By(-1),
        Key::Down | Key::Right if mode == Mode::Stack => Step::By(1),
        Key::PageUp if mode == Mode::Stack => Step::By(-stack::PAGE),
        Key::PageDown if mode == Mode::Stack => Step::By(stack::PAGE),
        Key::PageUp => by_lines(-page),
        Key::PageDown => by_lines(page),
        key if *key == along[0] => by_lines(-1),
        key if *key == along[1] => by_lines(1),
        // To the side of a row is nothing.
        key if across.contains(key) && mode.is_rows() => return None,
        key if *key == across[0] => Step::By(-1),
        key if *key == across[1] => Step::By(1),
        _ => return None,
    })
}
