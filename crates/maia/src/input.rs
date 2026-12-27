//! What a key press does, from the whole window down to the list.

use maia_config::Command;
use maia_config::settings::CharKeyAction;
use rune::{Key, KeyEvent, Mods, PointerButton, PointerEvent, Tx, WheelEvent};

use crate::app::App;
use crate::keys::{self, Meaning, Pressed};
use crate::list::Mode;
use crate::tab::{Glance, Reach, Step};
use crate::views::stack;

/// Seconds within which letters typed over the list belong to one name.
const TYPING: f64 = 0.9;

/// Letters typed over the list to go to a name.
#[derive(Debug, Default)]
pub struct Typing {
    text: String,
    at: f64,
}

/// Hears of every press of a button: notes where the pointer is, for a menu to open there.
pub fn pointed(app: &mut App, _: PointerButton, at: PointerEvent, _: &mut Tx) {
    app.input.pointed = Some([at.window_x, at.window_y]);
    app.input.early = None;
}

/// Every key press comes here first. True when it was for Maia, not for a field.
pub fn key(app: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    app.input.pointed = None;
    if !tx.key_repeat() {
        app.input.early = None;
    }
    if app.input.hints.is_some() {
        if !tx.key_repeat() {
            app.hint_key(event, tx);
        }
        return true;
    }
    // Over menus and dialogs as well.
    if let Some(chord) = keys::chord(event)
        && app
            .keymap
            .bindings(Command::Hints)
            .iter()
            .any(|own| *own == [chord])
    {
        App::show_hints(tx);
        return true;
    }
    if tx.key_repeat() && !app.goes_on(event, tx) {
        return app.key_again(event, tx);
    }
    if app.over.popup.is_some() {
        return app.menu_key(event, tx);
    }
    if app.over.dialog.is_none() && app.viewer_key(event, tx) {
        return true;
    }
    if app.over.dialog.is_none() && app.terminal_key(event, tx) {
        return true;
    }
    if app.over.dialog.is_none() && app.picker_key(event, tx) {
        return true;
    }
    let field = tx.text_focused();
    if app.underway.rename.is_some() && event.key == Key::Escape {
        app.rename_never(tx);
        return true;
    }
    if field && app.over.dialog.is_none() && app.preview_field_key(event, tx) {
        return true;
    }
    if field && app.field_key(event, tx) {
        return true;
    }
    if app.over.dialog.is_some() {
        return app.dialog_key(event, tx);
    }
    if !field && tx.focused().is_some() && tx.focus_visible() {
        // At a button that Tab led to.
        match event.key {
            // On to the next one, not into the next panel.
            Key::Tab => return false,
            Key::Escape => {
                tx.blur();
                return true;
            }
            _ => {}
        }
    }
    if app.page_key(event, tx) {
        return true;
    }
    if !field && app.show_key(event, tx) {
        return true;
    }
    if !field && app.lists_keys() && app.list_key(event, tx) {
        return true;
    }
    let Some(chord) = keys::chord(event) else {
        return false;
    };
    let chord = if app.input.pressed.so_far().is_empty() {
        keys::known(&app.keymap, chord, tx.key_base())
    } else {
        // The key after others.
        keys::bare(chord, tx.key_base())
    };
    if field && chord.edits() {
        return false;
    }
    let letter =
        matches!(&event.key, Key::Text(text) if text != " ") && event.mods == Mods::default();
    if letter && !field && app.settings.char_key_action != CharKeyAction::TriggerHotkey {
        return app.typed(event, tx);
    }
    match app.input.pressed.press(&app.keymap, chord, tx.clock()) {
        Meaning::Run(command) => {
            app.run(command, tx);
            true
        }
        Meaning::Start => true,
        Meaning::Nothing => !field && app.typed(event, tx),
    }
}

/// A button of the mouse that nothing under the pointer had a use for. True when a command has it.
pub fn button(app: &mut App, button: PointerButton, tx: &mut Tx) -> bool {
    if app.over.popup.is_some() || app.over.dialog.is_some() || app.is_viewing() {
        return false;
    }
    let Some(chord) = keys::of_mouse(button, tx.mods()) else {
        return false;
    };
    match app.input.pressed.press(&app.keymap, chord, tx.clock()) {
        Meaning::Run(command) => app.run(command, tx),
        Meaning::Start => {}
        Meaning::Nothing => return false,
    }
    true
}

impl App {
    /// A key in a field: what the list or the window still takes of it.
    fn field_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        let in_path = tx
            .focused()
            .is_some_and(|key| key.ends_with(&crate::chrome::path_key(id)));
        let in_filter = tx
            .focused()
            .is_some_and(|key| key.ends_with(&crate::chrome::filter_key(id)));
        if in_path && event.key == Key::Escape {
            self.underway.typing_path = None;
            tx.blur();
            return true;
        }
        let in_side = tx
            .focused()
            .is_some_and(|key| key.ends_with(crate::chrome::SIDE_FILTER));
        if in_side && event.key == Key::Escape {
            return self.close_side_filter(tx);
        }
        if !in_filter {
            return false;
        }
        match event.key {
            Key::Escape => self.clear_filter(id, tx),
            Key::Up | Key::Down | Key::PageUp | Key::PageDown if !event.mods.cmd => {
                return self.list_key(event, tx);
            }
            _ => return false,
        }
        true
    }

    /// The keys that move through the list.
    fn list_key(&mut self, event: &KeyEvent, _: &mut Tx) -> bool {
        let mods = event.mods;
        if mods.alt {
            return false;
        }
        let id = self.panels.active();
        let look = std::rc::Rc::clone(&self.look);
        let Some(panel) = self.panels.get_mut(id) else {
            return false;
        };
        let room = panel.room;
        let tab = panel.tab_mut();
        let reach = match (mods.shift, mods.cmd) {
            (true, _) => Reach::Run,
            (false, true) => Reach::Keep,
            (false, false) => Reach::One,
        };
        let mode = tab.mode();
        let laid = crate::list::lay(tab, &look, room);
        // Along the lines of the list, and across them.
        let (along, across) = if laid.along {
            ((Key::Left, Key::Right), (Key::Up, Key::Down))
        } else {
            ((Key::Up, Key::Down), (Key::Left, Key::Right))
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a screen has not that many rows"
        )]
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
        let key = &event.key;
        let step = match key {
            Key::Home => Step::First,
            Key::End => Step::Last,
            Key::Up | Key::Left if mode == Mode::Stack => Step::By(-1),
            Key::Down | Key::Right if mode == Mode::Stack => Step::By(1),
            Key::PageUp if mode == Mode::Stack => Step::By(-stack::PAGE),
            Key::PageDown if mode == Mode::Stack => Step::By(stack::PAGE),
            Key::PageUp => by_lines(-page),
            Key::PageDown => by_lines(page),
            key if *key == along.0 => by_lines(-1),
            key if *key == along.1 => by_lines(1),
            Key::Left | Key::Right if mode == Mode::Tree => {
                let open = *key == Key::Right;
                return self.tree_key(open, mods.shift);
            }
            Key::Left | Key::Right if mode == Mode::Columns => {
                self.column_step(*key == Key::Right);
                return true;
            }
            Key::Left | Key::Right if mode.is_rows() => return false,
            key if *key == across.0 => Step::By(-1),
            key if *key == across.1 => Step::By(1),
            _ => return false,
        };
        tab.step(step, reach);
        tab.glance = Some(Glance::Cursor);
        self.choice_moved(id);
        true
    }

    /// Left and Right in the tree: a folder opens, then the keyboard goes into it; it closes,
    /// then the keyboard goes to the folder it is in. With Shift all below it opens or closes.
    fn tree_key(&mut self, open: bool, all: bool) -> bool {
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
    fn typed(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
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
        let text = self.input.typing.text.clone();
        self.jump_to(&text);
        true
    }

    /// Goes to the next name that begins with `typed`. The same letter again goes on to the one
    /// after it.
    fn jump_to(&mut self, typed: &str) {
        let tab = self.tab_mut();
        if !tab.is_here() {
            return;
        }
        let mut letters = typed.chars();
        let first = letters.next();
        let again = typed.chars().count() > 1 && letters.all(|letter| Some(letter) == first);
        let wanted = if again {
            typed.chars().take(1).collect()
        } else {
            typed.to_owned()
        };
        let count = tab.view.items.len();
        let here = tab.choice.cursor.and_then(|id| tab.view.place(id));
        let from = here.map_or(0, |here| {
            here + usize::from(again || typed.chars().count() == 1)
        });
        let starts = |place: &usize| {
            let id = tab.view.items.get(place % count);
            id.and_then(|id| tab.item(*id))
                .is_some_and(|item| item.text().to_lowercase().starts_with(&wanted))
        };
        let Some(found) = (from..from + count).find(starts) else {
            return;
        };
        if let Some(id) = tab.view.items.get(found % count).copied() {
            tab.choice.only(id);
            tab.glance = Some(Glance::Cursor);
        }
    }

    /// Escape: closes what was opened last, or undoes what narrows the list, one at a time.
    fn step_back(&mut self, tx: &mut Tx) -> bool {
        let id = self.panels.active();
        if !self.input.pressed.so_far().is_empty() {
            self.input.pressed = Pressed::default();
            return true;
        }
        if !self.lists_keys() && self.close_page() {
            return true;
        }
        if self.tab_mut().deep.stop() {
            return true;
        }
        let tab = self.tab();
        if !tab.filter.text.is_empty() || tab.searches_contents() {
            self.clear_filter(id, tx);
        } else if tab.flat && tab.smart.is_none() {
            self.run(Command::ToggleFlatten, tx);
        } else if self.picking.is_some() {
            self.pick_nothing(tx);
        } else if !tab.choice.marks.is_empty() {
            self.tab_mut().choice.clear();
        } else if self.close_side_filter(tx) {
        } else if !self.underway.cut.is_empty() {
            self.underway.cut.clear();
        } else {
            return false;
        }
        true
    }
}

/// The wheel, once nothing under the pointer took it for itself. True when it goes the other way
/// round, and is handed to what scrolls there.
pub fn wheel(app: &mut App, event: WheelEvent, tx: &mut Tx) -> bool {
    if !app.settings.reverse_scroll {
        return false;
    }
    let below = tx
        .hover
        .as_ref()
        .and_then(|over| over.paths.first().cloned());
    let Some(below) = below else { return false };
    tx.forward_wheel_event_to(below, app.wheel_way(event));
    true
}

impl App {
    /// The wheel as it is meant: the other way round when that is set. What takes the wheel for
    /// itself asks here first.
    pub fn wheel_way(&self, event: WheelEvent) -> WheelEvent {
        if !self.settings.reverse_scroll {
            return event;
        }
        let mut turned = event;
        (turned.dx, turned.dy) = (-event.dx, -event.dy);
        turned.ticks = event.ticks.map(|ticks| -ticks);
        turned.ticks_x = event.ticks_x.map(|ticks| -ticks);
        turned.unrouted_dy = event.unrouted_dy.map(|way| -way);
        turned
    }
}
