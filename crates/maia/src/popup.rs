//! Menus: what they offer, where they are, and moving through them with the keyboard.
//!
//! A menu is [`Lines`] put together by whoever opens it. It can hold menus in it, which open
//! beside their line, a field that searches all of them, and lines that the person put at its
//! top.

mod draw;
mod lines;

use std::rc::Rc;
use std::time::Duration;

use maia_ui::{Item, Menu};
use rune::{Key, KeyEvent, TextEdit, Tx, WakeKey};

use crate::app::App;
use crate::keys;
use lines::Act;

pub use draw::{hung, popup};
pub use lines::{Lines, OWN};

/// Seconds that a menu beside a line stays open while the pointer goes sideways over others: it is
/// on its way to that menu.
const PASSES: f64 = 0.25;
/// Points the pointer moves before it shows which way it goes.
const STEP: f32 = 4.0;
/// Lines that Page Up and Page Down pass over.
const PAGE: usize = 8;

const WAKE: WakeKey = WakeKey::new(31);

/// Where a menu hangs.
#[derive(Clone, Debug, PartialEq)]
pub enum Hook {
    /// At a point of the window.
    Point([f32; 2]),
    /// Under the element with this key, in the room that there is.
    Under(String),
    /// Under the item of a list with this key, or over it where that shows more.
    Item(String),
}

/// One of the menus that are open beside each other.
struct Level {
    lines: Rc<Lines>,
    /// The line the keyboard or the pointer is at.
    marked: Option<usize>,
    /// The line of the menu before that it opened from.
    beside: usize,
}

/// A line that the pointer came to, and when its menu opens.
#[derive(Clone, Copy)]
struct Due {
    at: f64,
    level: usize,
    line: usize,
}

/// A menu that is open.
pub struct Popup {
    /// Where it hangs.
    pub hook: Hook,
    /// The key of the row in the sidebar that it is about.
    pub row: Option<String>,
    /// As it was given, before pinned lines were put first.
    whole: Lines,
    /// Its lines when nothing is typed, for which it has room all the time.
    all: Rc<Lines>,
    /// The menu itself and those that are open beside it. The first is always there.
    levels: Vec<Level>,
    /// What is typed to find a line.
    query: TextEdit,
    /// The sign of the row at the top that the keyboard is at.
    sign: Option<usize>,
    due: Option<Due>,
    /// Where the pointer was when it was last seen which way it goes, and whether that was to a
    /// side more than up or down.
    from: Option<[f32; 2]>,
    is_aside: bool,
    /// Told apart from the one before it, so that each comes in anew.
    id: u64,
}

impl Popup {
    /// The key of the menu that lies over the others.
    pub fn uppermost(&self) -> String {
        draw::level_key(self.id, self.levels.len().saturating_sub(1))
    }

    /// The level the keyboard is in: the last one with a mark.
    fn front(&self) -> usize {
        let marked = |level: &Level| level.marked.is_some();
        self.levels.iter().rposition(marked).unwrap_or(0)
    }

    fn act(&self, level: usize, line: usize) -> Option<&Act> {
        let lines = &self.levels.get(level)?.lines;
        lines.deeds.get(line).map(|line| &line.act)
    }

    /// Shows the menu at `line` beside it. With `enter` the keyboard goes into it.
    fn open(&mut self, level: usize, line: usize, enter: bool) -> bool {
        let Some(Act::More(inner)) = self.act(level, line) else {
            return false;
        };
        let inner = Rc::clone(inner);
        if let Some(from) = self.levels.get_mut(level) {
            from.marked = Some(line);
        }
        self.levels.truncate(level + 1);
        let first = enter.then(|| Item::step(&inner.items, None, true));
        self.levels.push(Level {
            lines: inner,
            marked: first.flatten(),
            beside: line,
        });
        self.due = None;
        true
    }

    /// Has the menu of the line `line` open beside it, or none when it has none.
    fn turn_to(&mut self, level: usize, line: usize) {
        self.due = None;
        if !self.open(level, line, false) {
            self.levels.truncate(level + 1);
        }
    }

    /// Has `lines` in place of those it was opened with, and stays where it is.
    fn renew(&mut self, mut lines: Lines, pins: &[String]) {
        lines.trim();
        self.whole = lines;
        self.look(pins);
    }

    /// Takes up what is typed, or all there is when nothing is.
    fn look(&mut self, pins: &[String]) {
        let typed = self.query.text.trim();
        let lines = if typed.is_empty() {
            self.whole.arranged(pins)
        } else {
            self.whole.find(typed, pins)
        };
        let lines = Rc::new(lines);
        if typed.is_empty() {
            self.all = Rc::clone(&lines);
        }
        let first = Item::step(&lines.items, None, true);
        self.levels = vec![Level {
            marked: first.filter(|_| !typed.is_empty()),
            lines,
            beside: 0,
        }];
        (self.sign, self.due) = (None, None);
    }

    fn move_to(&mut self, level: usize, line: Option<usize>) {
        self.levels.truncate(level + 1);
        if let Some(level) = self.levels.get_mut(level) {
            level.marked = line;
        }
        (self.sign, self.due) = (None, None);
    }

    /// Up and Down, `by` lines at a time.
    fn step(&mut self, forward: bool, by: usize) {
        let front = self.front();
        let Some(level) = self.levels.get(front) else {
            return;
        };
        let items = &level.lines.items;
        let row = front == 0 && self.query.text.is_empty() && !self.whole.bar.is_empty();
        let now = level.marked;
        if row && self.sign.is_none() {
            // The row of signs stands between the last line and the first.
            let edge = Item::step(items, None, !forward);
            if now == edge && now.is_some() || now.is_none() && !forward && by == 1 {
                self.levels.truncate(1);
                self.mark_sign(None, true);
                return;
            }
        }
        let mut at = now;
        for _ in 0..by {
            let next = Item::step(items, at, forward);
            let turned = at.zip(next).is_some_and(|(a, b)| (b > a) != forward);
            if by > 1 && turned {
                break;
            }
            at = next;
        }
        self.move_to(front, at);
    }

    /// Goes to the next sign of the row after `from`, or the one before it.
    fn mark_sign(&mut self, from: Option<usize>, forward: bool) {
        let count = self.whole.bar.len();
        let live = |at: &usize| self.whole.bar.get(*at).is_some_and(|sign| !sign.off);
        let next = match (from, forward) {
            (Some(from), true) => (from + 1..count).find(live),
            (Some(from), false) => (0..from).rev().find(live),
            (None, _) => (0..count).find(live),
        };
        if let Some(first) = self.levels.first_mut() {
            first.marked = None;
        }
        self.sign = next.or(from);
    }

    /// The key of the line that is marked, for the list to go there.
    fn marked_key(&self) -> Option<String> {
        let front = self.front();
        let line = self.levels.get(front)?.marked?;
        Some(Menu::line_key(&draw::level_key(self.id, front), line))
    }
}

impl App {
    /// Opens a menu of `lines` at `hook`, else where the pointer was pressed. When a key asked for
    /// it, it comes where the menu was that offered it, or under the bar.
    pub fn open_menu(&mut self, mut lines: Lines, hook: Option<Hook>, tx: &mut Tx) {
        lines.trim();
        if lines.is_empty() {
            return;
        }
        let last = self.over.popup_at.take();
        let hook = hook
            .or_else(|| self.input.pointed.map(Hook::Point))
            .or(last)
            .unwrap_or_else(|| self.under_bar());
        let id = self.number();
        let mut popup = Popup {
            hook,
            row: None,
            whole: lines,
            all: Rc::default(),
            levels: Vec::new(),
            query: TextEdit::new(""),
            sign: None,
            due: None,
            from: None,
            is_aside: false,
            id,
        };
        popup.look(&self.saved.pinned_ctx);
        if popup.whole.searched {
            if self.input.pointed.is_none() {
                popup.step(true, 1);
            }
            tx.focus_when_shown(draw::field_key(id), false);
        }
        self.over.popup = Some(popup);
        self.tab_mut().choose_no_other();
    }

    /// Whether a menu is open under the element `key`.
    pub fn is_open_under(&self, key: &str) -> bool {
        let popup = self.over.popup.as_ref();
        popup.is_some_and(|popup| matches!(&popup.hook, Hook::Under(under) if under == key))
    }

    /// A key while a menu is open. False when it is for the field at its top; it is never for
    /// what lies under the menu.
    pub fn menu_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(popup) = &mut self.over.popup else {
            return false;
        };
        let front = popup.front();
        let typing = !popup.query.text.is_empty();
        let types = keys::types(event.mods);
        match &event.key {
            Key::Escape if typing => {
                popup.query = TextEdit::new("");
                popup.look(&self.saved.pinned_ctx);
            }
            Key::Escape if front > 0 => popup.levels.truncate(front),
            Key::Escape => self.over.popup = None,
            Key::Down => popup.step(true, 1),
            Key::Up => popup.step(false, 1),
            Key::Tab => popup.step(!event.mods.shift, 1),
            Key::PageDown => popup.step(true, PAGE),
            Key::PageUp => popup.step(false, PAGE),
            Key::Home | Key::End if !typing => {
                popup.move_to(front, None);
                let lines = popup.levels.get(front).map(|level| Rc::clone(&level.lines));
                let edge =
                    lines.and_then(|lines| Item::step(&lines.items, None, event.key == Key::Home));
                popup.move_to(front, edge);
            }
            Key::Right | Key::Left if popup.sign.is_some() => {
                popup.mark_sign(popup.sign, event.key == Key::Right);
            }
            Key::Right if !typing => {
                let line = popup.levels.get(front).and_then(|level| level.marked);
                if let Some(line) = line {
                    popup.open(front, line, true);
                }
            }
            Key::Left if !typing => popup.levels.truncate(front.max(1)),
            Key::Enter => self.menu_enter(front, tx),
            Key::Command('d') if popup.whole.pins => {
                if let Some(line) = popup.levels.get(front).and_then(|level| level.marked) {
                    self.menu_pin(front, line, tx);
                }
            }
            Key::Text(typed) if !popup.whole.searched => {
                let typed = typed.to_lowercase();
                self.menu_letter(front, &typed);
            }
            Key::Text(typed) if types && !tx.text_focused() => {
                // Typed before the field had the keyboard.
                popup.query.insert(typed);
                popup.look(&self.saved.pinned_ctx);
            }
            _ => return !popup.whole.searched,
        }
        if let Some(key) = self.over.popup.as_ref().and_then(Popup::marked_key) {
            tx.scroll_into_view(key);
        }
        true
    }

    fn menu_enter(&mut self, front: usize, tx: &mut Tx) {
        let Some(popup) = &mut self.over.popup else {
            return;
        };
        if let Some(sign) = popup.sign {
            return self.menu_sign(sign, tx);
        }
        let Some(line) = popup.levels.get(front).and_then(|level| level.marked) else {
            return;
        };
        if !popup.open(front, line, true) {
            self.menu_choose(front, line, tx);
        }
    }

    /// Goes to the next line that begins with `typed`, as menus do.
    fn menu_letter(&mut self, front: usize, typed: &str) {
        let Some(popup) = &mut self.over.popup else {
            return;
        };
        let Some(level) = popup.levels.get(front) else {
            return;
        };
        let begins = |at: &usize| {
            let entry = level.lines.items.get(*at).and_then(Item::entry);
            entry.is_some_and(|it| !it.off && it.label.to_lowercase().starts_with(typed))
        };
        let count = level.lines.items.len();
        let from = level.marked.map_or(0, |at| at + 1);
        let found = (from..count).chain(0..from).find(begins);
        if found.is_some() {
            popup.move_to(front, found);
        }
    }

    /// The line `line` of the menu `level` was pressed.
    fn menu_choose(&mut self, level: usize, line: usize, tx: &mut Tx) {
        let Some(popup) = &mut self.over.popup else {
            return;
        };
        if popup.open(level, line, false) {
            return;
        }
        match popup.act(level, line).cloned() {
            // It takes the menu away itself, and learns from it where to open one of its own.
            Some(Act::Command(command)) => self.run(command, tx),
            Some(Act::Do(deed)) => {
                self.over.popup_at = self.over.popup.take().map(|popup| popup.hook);
                deed(self, tx);
            }
            _ => {}
        }
    }

    fn menu_sign(&mut self, at: usize, tx: &mut Tx) {
        let sign = self
            .over
            .popup
            .as_ref()
            .and_then(|popup| popup.whole.bar.get(at));
        if let Some(command) = sign.map(|sign| sign.command) {
            self.run(command, tx);
        }
    }

    /// The pointer came to a line.
    fn menu_point(&mut self, level: usize, line: usize, tx: &mut Tx) {
        let Some(popup) = &mut self.over.popup else {
            return;
        };
        popup.sign = None;
        // The menus before it stay marked at the lines this one opened from.
        let beside: Vec<usize> = popup.levels.iter().skip(1).map(|it| it.beside).collect();
        for (at, one) in popup.levels.iter_mut().enumerate() {
            one.marked = match at.cmp(&level) {
                std::cmp::Ordering::Less => beside.get(at).copied(),
                std::cmp::Ordering::Equal => Some(line),
                std::cmp::Ordering::Greater => None,
            };
        }
        let open = popup.levels.get(level + 1).map(|next| next.beside);
        let more = matches!(popup.act(level, line), Some(Act::More(_)));
        popup.due = None;
        if open == Some(line) || !more && open.is_none() {
            return;
        }
        if open.is_none() || !popup.is_aside {
            popup.turn_to(level, line);
            return;
        }
        popup.due = Some(Due {
            at: tx.clock() + PASSES,
            level,
            line,
        });
        tx.wake_after_key(WAKE, Duration::from_secs_f64(PASSES));
    }

    /// The pointer moved over the menus. When it goes up or down it means the line it is at, and
    /// not the menu that is open beside another.
    fn menu_moved(&mut self, to: [f32; 2], tx: &mut Tx) {
        let Some(popup) = &mut self.over.popup else {
            return;
        };
        let from = *popup.from.get_or_insert(to);
        let (aside, along) = ((to[0] - from[0]).abs(), (to[1] - from[1]).abs());
        if aside.max(along) >= STEP {
            (popup.from, popup.is_aside) = (Some(to), aside > along);
            if let Some(due) = popup.due.filter(|_| !popup.is_aside) {
                return popup.turn_to(due.level, due.line);
            }
        }
        tx.live_only();
    }

    /// Opens the menu of a line that the pointer has rested on. True when something changed.
    pub(crate) fn poll_menu(&mut self, clock: f64) -> bool {
        let Some(popup) = &mut self.over.popup else {
            return false;
        };
        let Some(due) = popup.due.filter(|due| clock >= due.at) else {
            return false;
        };
        popup.turn_to(due.level, due.line);
        true
    }

    /// Puts a line at the top of the menu, or takes it from there.
    fn menu_pin(&mut self, level: usize, line: usize, tx: &mut Tx) {
        let Some(popup) = &mut self.over.popup else {
            return;
        };
        let known = popup.levels.get(level);
        let known = known.and_then(|level| level.lines.deeds.get(line));
        let Some(id) = known
            .map(|line| line.id.clone())
            .filter(|id| !id.is_empty())
        else {
            return;
        };
        let pins = &mut self.saved.pinned_ctx;
        match pins.iter().position(|pin| *pin == id) {
            Some(at) => drop(pins.remove(at)),
            None => pins.push(id.clone()),
        }
        popup.look(pins);
        // The mark stays with the line that was moved.
        if let Some(first) = popup.levels.first() {
            let at = first.lines.deeds.iter().position(|line| line.id == id);
            popup.move_to(0, at);
        }
        self.keep_saved();
        if let Some(key) = self.over.popup.as_ref().and_then(Popup::marked_key) {
            tx.scroll_into_view(key);
        }
    }

    /// What is typed to find a line has changed.
    fn menu_typed(&mut self) {
        if let Some(popup) = &mut self.over.popup {
            popup.look(&self.saved.pinned_ctx);
        }
    }
}

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Opens the menu in the menu that is called `name`, as the pointer does.
    pub fn show_inner(&mut self, name: &str, tx: &mut Tx) {
        if let Some(popup) = &mut self.over.popup {
            let level = popup.levels.len().saturating_sub(1);
            let named = |item: &Item| item.entry().is_some_and(|entry| entry.label == name);
            let items = popup.levels.get(level).map(|level| &level.lines.items);
            let line = items.and_then(|items| items.iter().position(named));
            if let Some(line) = line {
                popup.open(level, line, true);
                let key = Menu::line_key(&draw::level_key(popup.id, level), line);
                tx.scroll_into_view(key);
            }
        }
    }

    /// Types `words` in the field of the menu.
    pub fn search_menu(&mut self, words: &str) {
        if let Some(popup) = &mut self.over.popup {
            popup.query = TextEdit::new(words);
        }
        self.menu_typed();
    }
}
