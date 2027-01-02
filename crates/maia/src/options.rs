//! Everything the person can set: parts of it beside a list, found by typing.

pub mod actions;
pub mod keys;
mod mac;
mod own;
mod signs;
mod table;
#[cfg(test)]
mod tests;
pub mod themes;
mod view;

use std::collections::HashMap;

use maia_config::{Category, Command, Settings};
use maia_ui::{Look, Went};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx, WakeKey};

use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::palette::{Rank, Typed};
use keys::KeyEditor;
use table::{Opt, Own, listed};

pub use table::{ALL, Deed, Part};

/// Wakes it to take what was typed for an option.
const WAKE: WakeKey = WakeKey::new(34);
/// Seconds without a key after which what is typed for an option holds: a font or a folder that
/// is half typed is none.
const PAUSE: f64 = 0.6;
/// Under this rank only the words about an option fit, which is worth showing when nothing else
/// does.
const NAMED: Rank = 900;
/// Commands listed below the options that were found.
const MOST: usize = 40;
/// Letters one option takes.
const LONGEST: usize = 400;

const FIND: &str = "options/find";
const LIST: &str = "options/list";

/// A line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// What the ones below are about.
    Head(&'static str),
    /// The option at this place of [`ALL`].
    One(usize),
    /// The keys of a command.
    Keys(Command),
}

/// Options, open.
pub struct Options {
    part: Part,
    find: TextEdit,
    lines: Vec<Line>,
    /// The line that Return is for, and whether arrows went there.
    at: usize,
    walks: bool,
    /// The option whose list of choices is open.
    open: Option<usize>,
    /// What is typed for those that take text.
    edits: HashMap<usize, TextEdit>,
    /// The one of them typed in last, and when it holds.
    due: Option<(usize, f64)>,
    /// The knob in the hand, and where it is.
    pulls: Option<(usize, f32)>,
    /// Which part is shown, and which was before.
    went: Went,
}

impl Options {
    /// Options with `part` shown.
    pub fn new(app: &App, part: Part) -> Self {
        let mut it = Self {
            part,
            find: TextEdit::default(),
            lines: Vec::new(),
            at: 0,
            walks: false,
            went: Went::default(),
            open: None,
            edits: HashMap::new(),
            due: None,
            pulls: None,
        };
        it.read_texts(&app.settings);
        it.look();
        it
    }

    /// The same with `text` typed.
    pub fn finding(app: &App, text: &str) -> Self {
        let mut it = Self::new(app, Part::Look);
        it.find = TextEdit::new(text);
        it.look();
        it
    }

    fn read_texts(&mut self, settings: &Settings) {
        for (at, opt) in ALL.iter().enumerate() {
            if let Some(text) = text_of(opt, settings) {
                self.edits.insert(at, TextEdit::new(text));
            }
        }
    }

    fn searches(&self) -> bool {
        !self.find.text.trim().is_empty()
    }

    /// Puts together what is listed.
    fn look(&mut self) {
        self.at = 0;
        self.walks = false;
        self.lines = if self.searches() {
            found(&Typed::new(&self.find.text))
        } else if self.part == Part::Keys {
            let of = |category: Category| {
                let all = Command::here();
                let all = all.filter(move |command| command.info().category == category);
                std::iter::once(Line::Head(category.title())).chain(all.map(Line::Keys))
            };
            Category::ALL.into_iter().flat_map(of).collect()
        } else {
            let mut lines = Vec::new();
            let mut group = "";
            for (at, opt) in listed().filter(|(_, opt)| opt.part == self.part) {
                if opt.group != group {
                    group = opt.group;
                    lines.push(Line::Head(group));
                }
                lines.push(Line::One(at));
            }
            lines
        };
        let first = self.rows().next();
        self.at = first.unwrap_or(0);
    }

    fn rows(&self) -> impl DoubleEndedIterator<Item = usize> {
        let lines = self.lines.iter().enumerate();
        lines
            .filter(|(_, line)| !matches!(line, Line::Head(_)))
            .map(|(at, _)| at)
    }

    /// The line that is marked, once arrows or typing marked one.
    fn marked(&self) -> Option<Line> {
        let shown = self.walks || self.searches();
        shown.then(|| self.lines.get(self.at).copied()).flatten()
    }

    fn step(&mut self, down: bool, tx: &mut Tx) {
        let next = if !self.walks && !self.searches() {
            self.rows().next()
        } else if down {
            self.rows().find(|at| *at > self.at)
        } else {
            self.rows().rev().find(|at| *at < self.at)
        };
        let over = || {
            if down {
                self.rows().next()
            } else {
                self.rows().next_back()
            }
        };
        let at = next.or_else(over).unwrap_or(0);
        self.at = at;
        self.walks = true;
        if let Some(line) = self.lines.get(self.at) {
            tx.scroll_into_view_in(LIST, view::key_of(*line));
        }
    }

    /// Shows `part`.
    fn turn(&mut self, part: Part, tx: &mut Tx) {
        self.part = part;
        self.find = TextEdit::default();
        self.open = None;
        self.look();
        tx.scroll_to_instant(LIST, 0.0, 0.0);
    }

    fn turn_by(&mut self, on: bool, app: &mut App, tx: &mut Tx) {
        let at = Part::ALL.iter().position(|part| *part == self.part);
        let (at, count) = (at.unwrap_or(0), Part::ALL.len());
        let next = if on { at + 1 } else { at + count - 1 } % count;
        if let Some(part) = Part::ALL.get(next) {
            app.options_part = *part;
            self.turn(*part, tx);
        }
    }

    /// What is typed for the option at `at` holds from now on.
    fn take(&mut self, app: &mut App) {
        let Some((at, _)) = self.due.take() else {
            return;
        };
        let (Some(opt), Some(edit)) = (ALL.get(at), self.edits.get(&at)) else {
            return;
        };
        let text: String = edit.text.trim().chars().take(LONGEST).collect();
        if text_of(opt, &app.settings).is_some_and(|now| now == text) {
            return;
        }
        match &opt.deed {
            Deed::Text(_, _, set) => set(&mut app.settings, text),
            Deed::Own(Own::Editor) => app.settings.editor = text,
            _ => return,
        }
        app.keep_settings();
    }

    /// Return on `line`: turns it, goes on to the next choice, or opens what it is about.
    fn act(&mut self, app: &mut App, line: Line, tx: &mut Tx) {
        let at = match line {
            Line::Head(_) => return,
            Line::Keys(command) => {
                app.show_over(KeyEditor::new(app, command));
                return;
            }
            Line::One(at) => at,
        };
        let Some(opt) = ALL.get(at).filter(|opt| opt.is_live(&app.settings)) else {
            return;
        };
        match &opt.deed {
            Deed::Switch(get, set) => {
                let on = get(&app.settings);
                set(&mut app.settings, !on);
                app.keep_settings();
            }
            Deed::Choice(..) => Self::nudge(app, at, 1),
            Deed::Number(_) => {}
            Deed::Text(..) | Deed::Own(Own::Editor) => tx.focus(view::control_of(at), false),
            Deed::Own(Own::Startup | Own::NewTab) => self.open = Some(at),
            Deed::Own(own) => own::act(app, *own, &self.find.text, tx),
        }
    }

    /// Goes on by `by` choices or steps.
    fn nudge(app: &mut App, at: usize, by: i32) {
        let Some(opt) = ALL.get(at).filter(|opt| opt.is_live(&app.settings)) else {
            return;
        };
        match &opt.deed {
            Deed::Switch(_, set) => set(&mut app.settings, by > 0),
            Deed::Choice(names, get, set) => {
                let count = i64::try_from(names.len()).unwrap_or(1).max(1);
                let now = i64::try_from(get(&app.settings)).unwrap_or(0);
                let next = (now + i64::from(by)).rem_euclid(count);
                set(&mut app.settings, usize::try_from(next).unwrap_or(0));
            }
            Deed::Number(it) => {
                let [least, most] = it.ends;
                let to = (it.get)(&app.settings) + if by > 0 { it.step } else { -it.step };
                (it.set)(&mut app.settings, to.clamp(least, most));
            }
            _ => return,
        }
        app.keep_settings();
    }

    fn put_back(&mut self, app: &mut App, at: usize) {
        if let Some(opt) = ALL.get(at) {
            opt.put_back(&mut app.settings);
            app.keep_settings();
            self.due = None;
            self.read_texts(&app.settings);
        }
    }

    /// Closes it, with what was typed last.
    fn leave(app: &mut App, _: &mut Tx) {
        app.in_dialog(|it: &mut Self, app| {
            it.take(app);
            News::Close
        });
    }
}

/// What is set for an option that takes text.
fn text_of<'a>(opt: &Opt, settings: &'a Settings) -> Option<&'a str> {
    match &opt.deed {
        Deed::Text(_, get, _) => Some(get(settings)),
        Deed::Own(Own::Editor) => Some(&settings.editor),
        _ => None,
    }
}

/// The options that fit, best first, and below them the commands whose keys can be changed.
fn found(typed: &Typed) -> Vec<Line> {
    let mut all: Vec<(Rank, usize)> = listed()
        .filter_map(|(at, opt)| {
            let also = [opt.about, opt.also, opt.group, opt.part.name()].join(" ");
            Some((typed.rank_with(opt.title, &also)?, at))
        })
        .collect();
    if all.iter().all(|(rank, _)| *rank < NAMED) && themes::is_named(typed) {
        let is_theme = |(_, opt): &(usize, &Opt)| matches!(opt.deed, Deed::Own(Own::Theme));
        all.extend(listed().find(is_theme).map(|(at, _)| (NAMED, at)));
    }
    all.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    if all.first().is_some_and(|(rank, _)| *rank >= NAMED) {
        all.retain(|(rank, _)| *rank >= NAMED);
    }
    let mut commands: Vec<(Rank, Command)> = Command::here()
        .filter_map(|command| Some((typed.rank(command.info().title)?, command)))
        .collect();
    commands.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    let mut lines: Vec<Line> = all.into_iter().map(|(_, at)| Line::One(at)).collect();
    if !commands.is_empty() {
        lines.push(Line::Head("Keys of commands"));
        let commands = commands.into_iter().take(MOST);
        lines.extend(commands.map(|(_, command)| Line::Keys(command)));
    }
    lines
}

impl Dialog for Options {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        view::view(self, app, cx)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if event.mods.cmd && matches!(event.key, Key::PageDown | Key::PageUp) {
            self.turn_by(event.key == Key::PageDown, app, tx);
            return News::Some;
        }
        // Controls in the list have keys of their own.
        let finds = tx.focused().is_none_or(|key| key == FIND);
        if self.open.is_some() || !finds {
            return News::None;
        }
        match (&event.key, self.marked()) {
            (Key::Down, _) => self.step(true, tx),
            (Key::Up, _) => self.step(false, tx),
            (Key::Enter, Some(line)) => self.act(app, line, tx),
            (Key::Left | Key::Right, Some(Line::One(at))) if self.walks => {
                let on = event.key == Key::Right;
                Self::nudge(app, at, if on { 1 } else { -1 });
            }
            _ => return News::None,
        }
        News::Some
    }

    fn is_page(&self, look: &Look) -> bool {
        look.is_windows()
    }

    fn typed(&mut self, _: &mut App, letter: &str, tx: &mut Tx) -> bool {
        self.find.insert(letter);
        self.look();
        tx.focus(FIND, false);
        true
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        match self.due {
            Some((_, due)) if due <= tx.clock() => {
                self.take(app);
                News::Some
            }
            Some((_, due)) => {
                tx.wake_at_key(WAKE, due);
                News::None
            }
            None => News::None,
        }
    }
}

impl App {
    /// Opens Options at `part`, or turns to it when it is open.
    pub fn show_options(&mut self, part: Part, tx: &mut Tx) {
        self.options_part = part;
        self.look_at_setup();
        if self.in_dialog(|it: &mut Options, _| {
            it.turn(part, tx);
            News::Some
        }) {
            return;
        }
        let options = Options::new(self, part);
        self.show(options);
    }

    pub(super) fn run_options(&mut self, command: Command, tx: &mut Tx) -> bool {
        match command {
            Command::Options => self.show_options(self.options_part, tx),
            Command::ChooseTheme => {
                let themes = themes::Themes::open(self);
                self.show(themes);
            }
            Command::CustomActions => {
                let actions = actions::Actions::new(self);
                self.show(actions);
            }
            _ => return false,
        }
        true
    }
}
