//! The terminal under the files: shells in tabs, one of them on screen, which goes along with the
//! folder the files are of.
//!
//! What a shell prints is looked at once a frame and only as far as it is in view. Between frames
//! it is read in the background, so output of any speed costs a frame's work and no more.

mod draw;
mod keys;
mod pane;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use maia_base::Wake;
use maia_config::Command;
use maia_desktop::editor::{self, Editor};
use maia_term::{Goal, Modifiers, Name, Panel, Place, Program, Search, Shells, Size, Span, View};
use rune::{TextEdit, Tx, WakeKey};

use crate::app::App;
use crate::place;
use crate::tab::Moment;

pub use keys::{composed, held};
#[cfg(test)]
pub use pane::USUAL;
pub use pane::{LEAST, edge, pane};

/// Wakes the window for the cursor's next blink, and for a search that has to be brought up to
/// date.
const BLINK: WakeKey = WakeKey::new(10);
const AGAIN: WakeKey = WakeKey::new(11);
/// Wakes it while a selection is drawn out over an edge.
const PULL: WakeKey = WakeKey::new(12);

/// Seconds the cursor is there and gone, and how long it goes on once nothing is typed: a window
/// that is left alone draws nothing.
const BEAT: f64 = 0.53;
const BLINKS: f64 = 10.0;

/// The key of what has the keyboard while one types into the terminal, and of its search field.
pub const SCREEN: &str = "terminal/screen";
pub const FIND: &str = "terminal/find";

/// The terminal's part of the window.
pub struct Terminal {
    shells: Shells,
    /// What is on screen, taken when there is something new.
    view: Option<View>,
    /// Its lines, told apart from those before them.
    numbered: draw::Numbered,
    /// What the shells are called, in the order of their tabs.
    names: Vec<Name>,
    /// How high it is, in points.
    pub height: f32,
    /// Whether keys go to it.
    pub has_keys: bool,
    /// The size of the part of the window that is its screen.
    room: [f32; 2],
    /// Something changed besides what was printed.
    stale: bool,
    /// What is searched for.
    find: Option<TextEdit>,
    /// Where the pointer is, in points from the first cell.
    pointer: Option<[f32; 2]>,
    /// Whether Ctrl is held, so that links are looked for.
    seeks: bool,
    /// The link under the pointer.
    link: Option<(Span, Goal)>,
    /// Where the pointer went down to select, until it moves.
    pressed: Option<Place>,
    /// Rows to go on by while a selection is drawn out over an edge.
    pull: isize,
    /// Parts of a row the wheel has turned.
    turned: f32,
    /// What an input method is putting together.
    composing: String,
    /// Whether the cursor is there just now, and since when it blinks.
    lit: bool,
    since: f64,
}

/// What is said in place of the terminal's own: that it could not begin.
const REFUSED: &str = "The terminal could not be started";

impl Terminal {
    /// Without a shell. `program` is what each new one runs. It was `left` this high before, or 0
    /// when there was none yet.
    pub fn new(program: Program, wake: Wake, left: f32) -> Self {
        Self {
            height: pane::height(left),
            shells: Shells::new(program, wake),
            view: None,
            numbered: draw::Numbered::default(),
            names: Vec::new(),
            has_keys: false,
            room: [0.0; 2],
            stale: false,
            find: None,
            pointer: None,
            seeks: false,
            link: None,
            pressed: None,
            pull: 0,
            turned: 0.0,
            composing: String::new(),
            lit: true,
            since: 0.0,
        }
    }

    /// Whether it is on screen.
    pub fn is_open(&self) -> bool {
        !self.shells.is_empty()
    }

    /// The cell at a point, held to the screen; its column and row in view.
    fn cell(&self, [x, y]: [f32; 2], cell: [f32; 2]) -> (usize, usize) {
        let size = self.view.as_ref().map_or(
            Size {
                columns: 1,
                rows: 1,
            },
            |view| view.size,
        );
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "held below"
        )]
        let at = |far: f32, of: f32, most: u16| {
            ((far / of).floor().max(0.0) as usize).min(usize::from(most).saturating_sub(1))
        };
        (at(x, cell[0], size.columns), at(y, cell[1], size.rows))
    }

    /// The same as a place that stays with its text.
    fn place(&self, at: [f32; 2], cell: [f32; 2]) -> Place {
        let (column, row) = self.cell(at, cell);
        let first = self.view.as_ref().map_or(0, |view| view.first);
        Place {
            row: first + row as u64,
            column,
        }
    }

    /// Something was typed: the cursor shows itself and blinks anew.
    fn stir(&mut self, clock: f64) {
        self.since = clock;
        self.lit = true;
        self.stale = true;
    }

    /// Looks for a link under the pointer.
    fn seek(&mut self, cell: [f32; 2]) -> bool {
        let place = self
            .pointer
            .filter(|_| self.seeks)
            .map(|at| self.place(at, cell));
        let found = place.and_then(|place| self.shells.shown()?.link(place));
        let new = found != self.link;
        self.link = found;
        new
    }

    /// Where the link under the pointer leads, when its words say something else, and whether it is
    /// in the upper half of the screen.
    fn leads(&self) -> Option<(&str, bool)> {
        let (span, goal) = self.link.as_ref()?;
        let Goal::Address { address, is_read } = goal else {
            return None;
        };
        let view = self.view.as_ref().filter(|_| !is_read)?;
        let is_high = span.from.row - view.first.min(span.from.row) < u64::from(view.size.rows / 2);
        Some((address, is_high))
    }

    /// Draws the selection out to the pointer.
    fn draw_out(&mut self, to: Place) {
        let Some(shell) = self.shells.shown() else {
            return;
        };
        if let Some(from) = self.pressed.filter(|from| *from != to) {
            shell.select(from, false);
            self.pressed = None;
        }
        if self.pressed.is_none() {
            shell.select(to, true);
        }
        self.stale = true;
    }
}

/// The folder of the panel in use, for a shell that goes along with it.
fn shown_folder(app: &App) -> (PathBuf, bool) {
    let tab = app.tab();
    (tab.path.clone(), tab.is_real() && tab.smart.is_none())
}

fn panel(shown: &(PathBuf, bool)) -> Panel<'_> {
    Panel {
        shows: &shown.0,
        folder: shown.1.then_some(&*shown.0),
    }
}

impl App {
    /// How large a cell is.
    pub(crate) fn terminal_cell(&self) -> [f32; 2] {
        draw::cell(self.settings.inspector_font_size)
    }

    /// Opens another shell in the folder shown. Whether there is one now.
    fn open_shell(&mut self) -> bool {
        let shown = shown_folder(self);
        if let Err(why) = self.terminal.shells.open(panel(&shown)) {
            self.notices.complain(format!("{REFUSED}: {why}"));
            return false;
        }
        (self.terminal.find, self.terminal.stale) = (None, true);
        true
    }

    /// The same, and gives it the keyboard.
    pub(crate) fn new_terminal(&mut self, tx: &mut Tx) {
        if self.open_shell() {
            self.type_in_terminal(tx);
        }
    }

    /// Gives the terminal the keyboard.
    pub(crate) fn type_in_terminal(&mut self, tx: &mut Tx) {
        self.terminal.stir(tx.clock());
        self.terminal.has_keys = true;
        tx.focus_when_shown(SCREEN, false);
    }

    /// Opens the terminal, goes into it, or closes it when the keyboard is there already.
    pub(crate) fn toggle_terminal(&mut self, tx: &mut Tx) {
        if !self.terminal.is_open() {
            self.new_terminal(tx);
        } else if self.terminal.has_keys || self.terminal.find.is_some() {
            self.close_terminals(tx);
        } else {
            self.type_in_terminal(tx);
        }
    }

    /// Closes every shell and with them the terminal.
    pub(crate) fn close_terminals(&mut self, tx: &mut Tx) {
        self.terminal.shells.close_all();
        self.terminal_gone(tx);
    }

    /// Closes the shell at `at` of the tabs.
    pub(crate) fn close_terminal(&mut self, at: usize, tx: &mut Tx) {
        let shown = shown_folder(self);
        self.terminal.shells.close(at, panel(&shown));
        self.shell_changed(tx);
    }

    /// Shows the shell at `at`.
    pub(crate) fn show_terminal(&mut self, at: usize, tx: &mut Tx) {
        let shown = shown_folder(self);
        self.terminal.shells.show(at, panel(&shown));
        self.shell_changed(tx);
    }

    /// Shows the shell after the one on screen, or the one before.
    pub(crate) fn turn_terminal(&mut self, forward: bool, tx: &mut Tx) {
        let shown = shown_folder(self);
        self.terminal.shells.switch(forward, panel(&shown));
        self.shell_changed(tx);
    }

    /// Another shell is on screen, or none: what belonged to the one before goes.
    fn shell_changed(&mut self, tx: &mut Tx) {
        let terminal = &mut self.terminal;
        (terminal.link, terminal.pressed, terminal.pull) = (None, None, 0);
        terminal.composing.clear();
        // Each shell keeps its own search, and the field shows that of the one on screen.
        let query = terminal
            .shells
            .shown()
            .and_then(|shell| Some(TextEdit::new(shell.search.as_ref()?.query())));
        terminal.find = query;
        if terminal.is_open() {
            self.type_in_terminal(tx);
        } else {
            self.terminal_gone(tx);
        }
    }

    fn terminal_gone(&mut self, tx: &mut Tx) {
        let terminal = &mut self.terminal;
        (terminal.view, terminal.find, terminal.link) = (None, None, None);
        terminal.numbered = draw::Numbered::default();
        terminal.names.clear();
        if std::mem::take(&mut terminal.has_keys) {
            tx.blur();
        }
    }

    /// Opens the search, with the text selected in it.
    pub(crate) fn find_in_terminal(&mut self, tx: &mut Tx) {
        let Some(shell) = self.terminal.shells.shown() else {
            return;
        };
        let chosen = shell.selected_text().filter(|text| !text.contains('\n'));
        let search = shell.search.get_or_insert_with(Search::default);
        if let Some(chosen) = chosen {
            search.set_query(chosen);
        }
        let mut edit = TextEdit::new(search.query());
        (edit.anchor, edit.focus) = (0, edit.text.len());
        self.terminal.find = Some(edit);
        self.terminal.stale = true;
        tx.focus_when_shown(FIND, false);
    }

    /// Closes the search and goes back to typing.
    pub(crate) fn end_terminal_search(&mut self, tx: &mut Tx) {
        self.terminal.find = None;
        if let Some(shell) = self.terminal.shells.shown() {
            shell.search = None;
        }
        self.type_in_terminal(tx);
    }

    /// What is searched for was changed.
    fn terminal_query(&mut self) {
        let Terminal { shells, find, .. } = &mut self.terminal;
        if let (Some(shell), Some(edit)) = (shells.shown(), find) {
            shell
                .search
                .get_or_insert_with(Search::default)
                .set_query(edit.text.as_str());
        }
        self.terminal.stale = true;
    }

    fn step_terminal_search(&mut self, forward: bool) {
        if let Some(shell) = self.terminal.shells.shown() {
            shell.step_search(forward);
        }
        self.terminal.stale = true;
    }

    /// Opens what the link under the pointer leads to.
    fn open_goal(&mut self, goal: Goal) {
        let launcher = Arc::clone(&self.engines.launcher);
        let (path, line) = match goal {
            Goal::Address { address, .. } => {
                let open = move || launcher.open_address(&address, None).err();
                return self.launching.push(self.engines.errand(open));
            }
            Goal::Path {
                path,
                is_folder: true,
                ..
            } => {
                let id = self.panels.active();
                return self.go(id, Moment::new(path));
            }
            Goal::Path { path, line, .. } => (path, line),
        };
        let found = line.and_then(|_| {
            let tools = &self.engines.around.tools;
            Editor::find(&self.settings.editor, &editor::from_environment(), tools)
        });
        let Some(editor) = found else {
            return self.show_file(&path);
        };
        let name = place::name(&path);
        let at = line.map_or(name.clone(), |line| format!("{name}:{line}"));
        self.notices.say(format!("Opened {at} in {}", editor.label));
        let open = move || editor.open(&launcher, &path, line).err();
        self.launching.push(self.engines.errand(open));
    }

    /// Copies the text selected in the terminal.
    pub(crate) fn copy_from_terminal(&mut self, tx: &mut Tx) {
        let chosen = self
            .terminal
            .shells
            .shown()
            .and_then(|shell| shell.selected_text());
        if let Some(text) = chosen.filter(|text| !text.is_empty()) {
            tx.copy(text);
        }
    }

    fn type_pasted(&mut self, text: &str, tx: &mut Tx) {
        if text.is_empty() {
            return;
        }
        let Some(shell) = self.terminal.shells.shown() else {
            return;
        };
        if !shell.paste(text) {
            self.notices
                .complain("The program in the terminal takes no more text just now");
        }
        self.terminal.stir(tx.clock());
    }

    /// The person's own terminal, in the folder shown.
    pub(crate) fn open_own_terminal(&mut self) {
        let (path, real) = shown_folder(self);
        let home = &self.engines.around.folders.home;
        let folder = if real { path } else { home.clone() };
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            let why = launcher.open_terminal(&folder, None).err()?;
            Some(format!("{REFUSED}: {why}"))
        }));
    }

    pub(crate) fn run_terminal(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::TerminalPanel => self.toggle_terminal(tx),
            Command::NewTerminal => self.new_terminal(tx),
            Command::CloseTerminal => {
                self.close_terminal(self.terminal.shells.shown_index(), tx);
            }
            Command::NextTerminal => self.turn_terminal(true, tx),
            Command::PrevTerminal => self.turn_terminal(false, tx),
            Command::FindInTerminal => self.find_in_terminal(tx),
            Command::OpenTerminal => self.open_own_terminal(),
            _ => return false,
        }
        true
    }

    pub(crate) fn on_terminal(&self, command: Command) -> Option<bool> {
        (command == Command::TerminalPanel).then(|| self.terminal.is_open())
    }

    /// Whether a command of the terminal has something to do; `None` for the others.
    pub(crate) fn can_terminal(&self, command: Command) -> Option<bool> {
        let count = self.terminal.shells.list().len();
        Some(match command {
            Command::CloseTerminal | Command::FindInTerminal => count > 0,
            Command::NextTerminal | Command::PrevTerminal => count > 1,
            _ => return None,
        })
    }

    /// Takes in what the shells printed. True when there is something new to draw.
    pub(crate) fn poll_terminal(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if !self.terminal.is_open() {
            return false;
        }
        let shown = shown_folder(self);
        if self.terminal.shells.close_ended(panel(&shown)) {
            self.shell_changed(tx);
            if !self.terminal.is_open() {
                return true;
            }
        }
        let cell = self.terminal_cell();
        let still = self.look.still;
        let terminal = &mut self.terminal;
        terminal.shells.follow(panel(&shown));
        let size = draw::fits(terminal.room, cell);
        if terminal.room[1] > 0.0 && terminal.view.as_ref().is_none_or(|view| view.size != size) {
            terminal.shells.resize(size);
            terminal.stale = true;
        }
        let mut changed = false;
        if terminal.pull != 0 {
            changed |= terminal.pull_on(cell, tx);
        }
        let Some(shell) = terminal.shells.shown() else {
            return changed;
        };
        let new = shell.pty().is_fresh() | std::mem::take(&mut terminal.stale);
        if new {
            let view = shell.view();
            if let Some(rest) = shell.look_again() {
                terminal.stale = true;
                tx.wake_after_key(AGAIN, rest.max(Duration::from_millis(16)));
            }
            terminal.sees(view);
            terminal.names = terminal
                .shells
                .list_mut()
                .iter_mut()
                .map(|it| it.name().clone())
                .collect();
            changed = true;
        }
        if terminal.seeks {
            changed |= terminal.seek(cell);
        }
        let lit = !terminal.blinks(clock, still) || terminal.is_beat(clock);
        changed |= lit != std::mem::replace(&mut terminal.lit, lit);
        if terminal.blinks(clock, still) {
            let beats = ((clock - terminal.since) / BEAT).floor() + 1.0;
            tx.wake_at_key(BLINK, terminal.since + beats * BEAT);
        }
        changed
    }
}

impl Terminal {
    /// `view` is on screen now.
    fn sees(&mut self, view: View) {
        self.numbered.take(&view.lines);
        self.view = Some(view);
    }

    fn blinks(&self, clock: f64, still: bool) -> bool {
        self.has_keys && !still && clock - self.since < BLINKS
    }

    /// Whether the cursor is there at this beat.
    fn is_beat(&self, clock: f64) -> bool {
        ((clock - self.since) / BEAT).floor() % 2.0 == 0.0
    }

    /// Goes on over the edge a selection is drawn out over.
    fn pull_on(&mut self, cell: [f32; 2], tx: &mut Tx) -> bool {
        let (Some(at), Some(shell)) = (self.pointer, self.shells.shown()) else {
            self.pull = 0;
            return false;
        };
        let rows = self.pull;
        shell.pty().screen(|screen| screen.scroll(rows));
        let view = shell.view();
        self.sees(view);
        let to = self.place(at, cell);
        self.draw_out(to);
        tx.wake_after_key(PULL, Duration::from_millis(40));
        true
    }
}

/// Types the text that was copied.
fn paste(tx: &mut Tx) {
    tx.read_clipboard(|app: &mut App, held: &rune::ClipboardContent, tx| {
        app.type_pasted(held.text(), tx);
    });
}

/// The keys held, as programs in a terminal know them.
fn modifiers(mods: rune::Mods) -> Modifiers {
    Modifiers {
        shift: mods.shift,
        alt: mods.alt,
        ctrl: mods.ctrl,
    }
}

#[cfg(any(test, feature = "pictures"))]
impl App {
    /// Gives the terminal another program than the person's shell.
    pub fn terminal_runs(&mut self, program: Program) {
        self.terminal = Terminal::new(program, self.engines.bell.wake(), self.terminal.height);
    }

    /// The text on the terminal's screen, a line for each row.
    #[cfg(test)]
    pub fn terminal_text(&self) -> String {
        let lines = self.terminal.view.iter().flat_map(|view| &view.lines);
        let rows: Vec<&str> = lines.map(|line| line.text.trim_end()).collect();
        rows.join("\n") + "\n"
    }

    /// The place of the shell on screen among the tabs, and the columns it has.
    #[cfg(test)]
    pub fn terminal_is(&self) -> (usize, u16) {
        let columns = self
            .terminal
            .view
            .as_ref()
            .map_or(0, |view| view.size.columns);
        (self.terminal.shells.shown_index(), columns)
    }

    /// A shell that has printed something, for pictures: `keys` says whether it has the keyboard
    /// and `find` what is searched for in it.
    #[cfg(any(test, feature = "pictures"))]
    pub fn terminal_shows(&mut self, keys: bool, find: Option<&str>) {
        if !self.open_shell() {
            return;
        }
        self.terminal.has_keys = keys;
        std::thread::sleep(Duration::from_millis(150));
        self.terminal.find = find.map(TextEdit::new);
        let shell = self.terminal.shells.shown();
        if let (Some(shell), Some(find)) = (shell, find) {
            let search = shell.search.get_or_insert_with(Search::default);
            search.set_query(find);
        }
        self.terminal.stale = true;
    }
}
