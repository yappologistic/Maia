//! A shell in the terminal pane, with what the pane keeps of it while another one is shown: the
//! text selected, a search, and what it is called.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use maia_base::names::shell_word;
use maia_base::tool::Tool;
use maia_base::{Wake, work};

use crate::goal::{Goal, Goals};
use crate::keys::{Key, key_bytes, paste_bytes, text_bytes};
use crate::mouse::{Button, Modifiers, MouseEvent};
use crate::prompt::Prompts;
use crate::pty::Pty;
use crate::screen::Size;
use crate::screen::read::{Place, Span, View};
use crate::search::{Search, Updated};

/// Notches of the wheel that are passed on at once. More is a wheel that spins freely.
const MOST_NOTCHES: usize = 100;

/// Which program a new shell is, and what it starts with.
#[derive(Clone, Debug)]
pub struct Program {
    /// Its absolute path.
    pub path: PathBuf,
    /// Its arguments.
    pub arguments: Vec<OsString>,
}

impl Program {
    /// The person's shell, as `$SHELL` names it; `/bin/sh` when that is not a full path.
    pub fn shell(variable: Option<OsString>) -> Self {
        let named = variable
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        Self {
            path: named.unwrap_or_else(|| "/bin/sh".into()),
            arguments: Vec::new(),
        }
    }

    fn tool(&self, folder: &Path) -> io::Result<Tool> {
        Ok(Tool::program(&self.path)?
            .args(&self.arguments)
            .within(folder))
    }
}

/// What a shell is called.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Name {
    /// The title a program gave it, or else its folder, with `~` for the home folder.
    pub full: String,
    /// The same, short enough for a tab: of a folder only its own name.
    pub short: String,
}

/// Where the mouse is, for a program that wants to hear of it.
#[derive(Clone, Copy, Debug, Default)]
struct Pointer {
    /// The button whose press the program was told of.
    held: Option<Button>,
    /// The cell it was told of last.
    cell: Option<(usize, usize)>,
}

/// A shell in the terminal pane.
#[derive(Debug)]
pub struct Shell {
    pty: Pty,
    id: u64,
    wake: Wake,
    /// The folder it was started in or sent to last.
    folder: PathBuf,
    /// The folder the panel showed when that was last looked at.
    pub(crate) seen: PathBuf,
    /// Counts the folders it was sent to, so that only the newest is gone to.
    moves: Arc<AtomicU64>,
    name: Name,
    /// The changes of the screen it was named for.
    named: Option<u64>,
    /// Where a selection was begun and where it reaches.
    selection: Option<(Place, Place)>,
    /// A search of what it printed, while there is one.
    pub search: Option<Search>,
    /// When the search has to be looked at again though nothing wakes the interface.
    search_again: Option<Duration>,
    pointer: Pointer,
    goals: Goals,
    /// Something was typed at the prompt and not sent yet.
    drafts: bool,
    prompts: Prompts,
}

impl Shell {
    pub(crate) fn start(
        program: &Program,
        folder: PathBuf,
        size: Size,
        id: u64,
        wake: &Wake,
    ) -> io::Result<Self> {
        let pty = Pty::start(program.tool(&folder)?, size, wake.clone())?;
        Ok(Self {
            pty,
            id,
            wake: wake.clone(),
            seen: PathBuf::new(),
            folder,
            moves: Arc::default(),
            name: Name::default(),
            named: None,
            selection: None,
            search: None,
            search_again: None,
            pointer: Pointer::default(),
            goals: Goals::default(),
            drafts: false,
            prompts: Prompts::default(),
        })
    }

    /// A number no other shell of this pane has or had.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The terminal it runs on.
    pub fn pty(&self) -> &Pty {
        &self.pty
    }

    /// What there is to draw. A search is brought up to date first, and its match scrolled to
    /// when it is a new one.
    pub fn view(&mut self) -> View {
        self.pty.is_fresh();
        let (search, again) = (&mut self.search, &mut self.search_again);
        *again = None;
        self.pty.screen(|screen| {
            match search
                .as_mut()
                .map(|search| search.update(screen, Instant::now()))
            {
                Some(Updated::Later(rest)) => *again = Some(rest),
                Some(Updated::Show(found)) => screen.show(found.from.row),
                Some(Updated::Same) | None => {}
            }
            screen.view()
        })
    }

    /// How long until the view has to be taken again for the search to be right, as output came
    /// while it rested.
    pub fn look_again(&self) -> Option<Duration> {
        self.search_again
    }

    /// Goes to the next match of the search, or the one before.
    pub fn step_search(&mut self, forward: bool) {
        if let Some(found) = self.search.as_mut().and_then(|search| search.step(forward)) {
            self.pty.screen(|screen| screen.show(found.from.row));
        }
    }

    /// Sends what a key means to programs. With Shift, the keys that go through pages scroll
    /// back through what was printed instead, unless a full-screen program is shown.
    pub fn key(&mut self, key: Key, held: Modifiers) {
        let (application_cursor, alternate, size) = self.pty.screen(|screen| {
            (
                screen.application_cursor(),
                screen.is_alternate(),
                screen.size(),
            )
        });
        let page = isize::try_from(size.rows.saturating_sub(1).max(1)).unwrap_or(1);
        let rows = match key {
            Key::PageUp => Some(page),
            Key::PageDown => Some(-page),
            Key::Home => Some(isize::MAX),
            Key::End => Some(isize::MIN),
            _ => None,
        };
        if let Some(rows) = rows.filter(|_| held.shift && !held.ctrl && !held.alt && !alternate) {
            return self.pty.screen(|screen| screen.scroll(rows));
        }
        let mut is_sent = false;
        match key {
            Key::Enter => is_sent = true,
            Key::Character('c' | 'C') if held.ctrl => self.drafts = false,
            // These bring a command from before, or what was cut.
            Key::Up | Key::Down => self.drafts |= self.pty.is_idle(),
            Key::Character('p' | 'n' | 'r' | 's' | 'y') if held.ctrl => {
                self.drafts |= self.pty.is_idle();
            }
            _ => {}
        }
        self.typed(&key_bytes(key, held, application_cursor));
        if is_sent {
            self.entered();
        }
    }

    /// Sends typed text, with Alt held or not.
    pub fn text(&mut self, text: &str, alt: bool) {
        self.drafts |= self.pty.is_idle();
        self.typed(&text_bytes(text, alt));
    }

    /// Pastes text. `false` when it is too much for a program that does not read its input;
    /// nothing of it was sent then.
    pub fn paste(&mut self, text: &str) -> bool {
        let bracketed = self.pty.screen(|screen| screen.bracketed_paste());
        // Without the brackets a line break sends what is before it.
        let is_sent = !bracketed && text.ends_with(['\n', '\r']);
        self.drafts = !is_sent && (self.drafts || self.pty.is_idle());
        let taken = self.typed(&paste_bytes(text, bracketed));
        if taken && !bracketed && text.contains(['\n', '\r']) {
            self.prompts
                .entered(self.pty.screen(|screen| screen.prompts()));
        }
        taken
    }

    /// What was typed is a command now, or a part of one.
    fn entered(&mut self) {
        self.drafts = false;
        self.prompts
            .entered(self.pty.screen(|screen| screen.prompts()));
    }

    /// Sends input and shows the newest rows again.
    fn typed(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        // A folder that is still being looked for is not gone to in the middle of this.
        self.moves.fetch_add(1, Ordering::AcqRel);
        let pty = &self.pty;
        self.prompts.typed(|| {
            pty.is_idle()
                .then(|| pty.screen(|screen| screen.before_cursor()))
        });
        self.pty.screen(|screen| screen.scroll(isize::MIN));
        self.pty.send(bytes)
    }

    /// Tells the program of the mouse at a cell of the screen, when it asked to hear of it and
    /// Shift is not held. `false` when it is for the pane: to select text, say.
    pub fn mouse(&mut self, event: MouseEvent, column: usize, row: usize, held: Modifiers) -> bool {
        let mouse = self.pty.screen(|screen| screen.mouse());
        if !mouse.is_wanted() || held.shift {
            self.pointer = Pointer::default();
            return false;
        }
        let event = match event {
            MouseEvent::Press(button) => {
                self.pointer.held = Some(button);
                event
            }
            // The press of this one was not for the program.
            MouseEvent::Release(button) if self.pointer.held != Some(button) => return true,
            MouseEvent::Release(_) => {
                self.pointer.held = None;
                event
            }
            MouseEvent::Move(_) if self.pointer.cell == Some((column, row)) => return true,
            MouseEvent::Move(_) => MouseEvent::Move(self.pointer.held),
            MouseEvent::WheelUp | MouseEvent::WheelDown => event,
        };
        self.pointer.cell = Some((column, row));
        if let Some(report) = mouse.report(event, column, row, held) {
            self.pty.send(&report);
        }
        true
    }

    /// Turns the wheel by `rows`, up when it is more than zero, with the pointer over a cell. A
    /// program that asked for the mouse hears of it, in another full-screen one it moves the
    /// cursor, and else it scrolls back through what was printed.
    pub fn wheel(&mut self, rows: isize, column: usize, row: usize, held: Modifiers) {
        let up = rows > 0;
        let notches = rows.unsigned_abs().min(MOST_NOTCHES);
        let (mouse, alternate, application_cursor) = self.pty.screen(|screen| {
            (
                screen.mouse(),
                screen.is_alternate(),
                screen.application_cursor(),
            )
        });
        let event = if up {
            MouseEvent::WheelUp
        } else {
            MouseEvent::WheelDown
        };
        if let Some(report) = mouse
            .report(event, column, row, held)
            .filter(|_| !held.shift)
        {
            self.pty.send(&report.repeat(notches));
        } else if alternate {
            let key = if up { Key::Up } else { Key::Down };
            self.pty
                .send(&key_bytes(key, Modifiers::default(), application_cursor).repeat(notches));
        } else {
            self.pty.screen(|screen| screen.scroll(rows));
        }
    }

    /// Begins to select text at a cell, or ends a selection there when `extend` is set and one
    /// was begun.
    pub fn select(&mut self, place: Place, extend: bool) {
        let from = self
            .selection
            .filter(|_| extend)
            .map_or(place, |(from, _)| from);
        self.selection = Some((from, place));
    }

    /// Selects the word at a cell, as a double click does.
    pub fn select_word(&mut self, place: Place) {
        self.selection = self
            .pty
            .screen(|screen| screen.word(place))
            .map(|span| (span.from, span.to));
    }

    /// Selects the whole line at a cell, as a triple click does.
    pub fn select_line(&mut self, place: Place) {
        let span = self.pty.screen(|screen| screen.line(place.row));
        self.selection = Some((span.from, span.to));
    }

    /// Selects nothing.
    pub fn select_nothing(&mut self) {
        self.selection = None;
    }

    /// The text selected, as cells.
    pub fn selection(&self) -> Option<Span> {
        self.selection.map(|(from, to)| Span::new(from, to))
    }

    /// The text selected.
    pub fn selected_text(&self) -> Option<String> {
        self.selection()
            .map(|span| self.pty.screen(|screen| screen.text(span)))
    }

    /// The link at a cell, once it is known to lead somewhere, and the text it takes. While a
    /// path is being looked for there is none, and the pane is woken once it was found.
    pub fn link(&mut self, place: Place) -> Option<(Span, Goal)> {
        let (goals, pid, wake) = (&mut self.goals, self.pty.pid(), &self.wake);
        self.pty.screen(|screen| goals.at(screen, place, pid, wake))
    }

    /// Looks for the files behind links anew: called when the person starts to look for some.
    pub fn forget_links(&mut self) {
        self.goals.forget();
    }

    /// Fits it to another size. The rows are numbered anew then, so nothing is selected.
    pub(crate) fn resize(&mut self, size: Size) {
        self.pty.resize(size);
        self.selection = None;
    }

    /// Shows or hides it.
    pub(crate) fn set_shown(&mut self, shown: bool) {
        self.pty.set_shown(shown);
        self.pointer = Pointer::default();
        self.goals.forget();
    }

    /// Sends it to a folder, when it waits for a new command and is not there already. A program
    /// in it is never typed into, nor is a command that is half typed or goes on in more lines.
    pub(crate) fn go_to(&mut self, folder: &Path) {
        if self.drafts || !self.pty.is_idle() {
            return;
        }
        let Some(command) = change_folder(folder) else {
            return;
        };
        let (marked, before) = self
            .pty
            .screen(|screen| (screen.prompts(), screen.before_cursor()));
        if !self.prompts.take(marked, &before) {
            return;
        }
        let number = self.moves.fetch_add(1, Ordering::AcqRel) + 1;
        let (prompt, moves, folder) = (
            self.pty.prompt(),
            Arc::clone(&self.moves),
            folder.to_owned(),
        );
        self.folder.clone_from(&folder);
        // On a thread, as a folder on a far disk can take its time to say that it is one.
        work::start("terminal folder", move || {
            let wanted = folder.is_dir() && !prompt.is_in(&folder);
            if wanted && prompt.is_idle() && moves.load(Ordering::Acquire) == number {
                prompt.send(command.as_bytes());
            }
        });
    }

    /// What it is called now. Without a title that is the folder it said it is in, else the one
    /// it is in while it waits at its prompt; while a program runs it keeps the name it had.
    pub fn name(&mut self) -> &Name {
        let named = self.named;
        let news = self.pty.screen(|screen| {
            let changed = named != Some(screen.changes());
            changed.then(|| {
                (
                    screen.changes(),
                    screen.title().to_owned(),
                    screen.folder().map(PathBuf::from),
                )
            })
        });
        let Some((changes, title, said)) = news else {
            return &self.name;
        };
        self.named = Some(changes);
        if !title.is_empty() {
            self.name = Name {
                short: title.clone(),
                full: title,
            };
            return &self.name;
        }
        let at_prompt = || self.pty.is_idle().then(|| self.pty.folder()).flatten();
        let first = || self.name.full.is_empty().then(|| self.folder.clone());
        if let Some(folder) = said.or_else(at_prompt).or_else(first) {
            self.name = folder_name(&folder, &maia_base::paths::home());
        }
        &self.name
    }
}

/// The name of a shell that is in `folder`.
fn folder_name(folder: &Path, home: &Path) -> Name {
    let full = match folder.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    };
    let own = folder
        .file_name()
        .filter(|_| full != "~")
        .map(|name| name.to_string_lossy().into_owned());
    Name {
        short: own.unwrap_or_else(|| full.clone()),
        full,
    }
}

/// What to type to send a shell to a folder: first Ctrl+E and Ctrl+U, which take away what a
/// program left unread at the prompt, and a space, which keeps the command out of the history where
/// shells are told so. `None` for a folder whose name cannot be typed.
fn change_folder(folder: &Path) -> Option<String> {
    let folder = folder
        .to_str()
        .filter(|folder| !folder.contains(char::is_control))?;
    Some(format!("\x05\x15 cd -- {}\r", shell_word(folder)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_quoted_for_the_shell() {
        let typed = |folder: &str| change_folder(Path::new(folder));
        assert_eq!(
            typed("/tmp/a b; rm x").as_deref(),
            Some("\x05\x15 cd -- '/tmp/a b; rm x'\r")
        );
        assert_eq!(
            typed("/tmp/it's $HOME").as_deref(),
            Some("\x05\x15 cd -- '/tmp/it'\\''s $HOME'\r")
        );
        // Within quotes fish reads \' as a quote, which would let out what follows.
        assert_eq!(
            typed(r"/tmp/x\'; rm x; #").as_deref(),
            Some("\x05\x15 cd -- '/tmp/x'\\\\''\\''; rm x; #'\r")
        );
        assert_eq!(
            typed("/tmp/a\nrm x"),
            None,
            "a line break would run what follows"
        );
        assert_eq!(typed("/tmp/a\u{9b}x"), None);
    }

    #[test]
    fn a_folder_names_its_shell() {
        let name = |folder: &str| {
            let name = folder_name(Path::new(folder), Path::new("/home/someone"));
            (name.full, name.short)
        };
        let both = |full: &str, short: &str| (full.to_owned(), short.to_owned());
        assert_eq!(name("/home/someone"), both("~", "~"));
        assert_eq!(
            name("/home/someone/Pictures/Trip"),
            both("~/Pictures/Trip", "Trip")
        );
        assert_eq!(name("/srv/data"), both("/srv/data", "data"));
        assert_eq!(name("/"), both("/", "/"));
    }

    #[test]
    fn a_shell_that_is_no_path_is_not_run() {
        let path = |variable: Option<&str>| Program::shell(variable.map(OsString::from)).path;
        assert_eq!(path(Some("/usr/bin/fish")), Path::new("/usr/bin/fish"));
        assert_eq!(
            [path(None), path(Some("")), path(Some("zsh"))],
            ["/bin/sh"; 3].map(PathBuf::from)
        );
    }
}
