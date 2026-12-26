//! The preview of text: as its lines, or as what they mean where that is known.

mod blame;
mod level;
mod row;
pub(super) mod search;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::text::columns_of;
use maia_base::{Wake, say};
use maia_config::Command;
use maia_git::Repository;
use maia_text::diff::Diff;
use maia_text::encoding::{Encoding, Written};
use maia_text::environment::Environment;
use maia_text::follow::{Change, Filter, Follower, Known, Log};
use maia_text::large::{Copied, LargeFile, View};
use maia_text::lines::{Lines, real_byte, shown};
use maia_text::preview::{self, Body, Kind, Shape};
use maia_text::select::{Place as Spot, Selection, copied};
use maia_ui::{IconButton, Item, TextField, icons, line, style};
use rune::{El, Key, KeyEvent, ScrollPos, Tx, VirtualDocumentCopyRange};

use self::blame::Who;
use self::row::Laid;
use self::search::Hunt;
use super::code::Colours;
use super::facts::Fact;
use super::paper::end_of;
use super::show::{Place, Show};
use super::subject::Subject;
use crate::app::App;
use crate::keys;
use crate::panels::Id;
use crate::popup::Lines as Menu;

/// Where the lines are.
enum Source {
    /// All of them in memory, or the end of a log.
    Whole(Log),
    /// Read from the disk where one looks.
    Large(Arc<LargeFile>),
}

/// What else is made of the lines.
enum Shaped {
    Nothing,
    Secrets(Environment),
    Changes(Diff),
}

/// A text.
pub struct Text {
    /// Where it can be read.
    path: PathBuf,
    kind: Kind,
    source: Source,
    shaped: Shaped,
    written: Option<Written>,
    language: Option<&'static str>,
    colours: Colours,
    /// Why it is not shown as what its name says it is.
    note: Option<String>,
    /// Up to where it was read, to be followed from there.
    known: Option<Known>,
    /// The number of the first line, unless what is before it was not read.
    first: Option<usize>,
    /// Columns of the longest line.
    longest: Cell<usize>,
    /// Another number whenever the lines are others.
    version: u64,
    /// The work tree the file is in.
    repository: Option<Repository>,
    laid: RefCell<Laid>,
    /// Where it is scrolled to, and the room it has.
    at: Cell<ScrollPos>,
    hunt: Option<Hunt>,
    follower: Option<Follower>,
    filter: Filter,
    who: Option<Who>,
    copying: Option<Receiver<Copied>>,
}

/// A number no other text has had.
fn another() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

fn widest<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    lines
        .map(|line| columns_of(&shown(line)))
        .max()
        .unwrap_or(0)
}

impl Text {
    /// Makes a preview of what was read of the file at `path`. Blocks.
    pub fn new(path: &Path, read: preview::Preview, repository: Option<Repository>) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let shaped = match read.shape {
            Some(Shape::Environment(secrets)) => Shaped::Secrets(secrets),
            Some(Shape::Diff(diff)) => Shaped::Changes(diff),
            _ => Shaped::Nothing,
        };
        let mut text = Self {
            path: path.to_owned(),
            kind: Kind::of(&name),
            source: Source::Whole(Log::default()),
            shaped,
            written: None,
            language: read.language,
            colours: Colours::default(),
            note: read.note,
            known: None,
            first: Some(1),
            longest: Cell::new(0),
            version: another(),
            repository,
            laid: RefCell::default(),
            at: Cell::default(),
            hunt: None,
            follower: None,
            filter: Filter::default(),
            who: None,
            copying: None,
        };
        match read.body {
            Body::Text(body) => {
                let lines = match &text.shaped {
                    // It says so itself when it is not whole.
                    Shaped::Changes(diff) => {
                        text.note = text.note.or_else(|| diff.note());
                        diff.text().clone()
                    }
                    _ => body.lines,
                };
                text.longest.set(widest(lines.iter()));
                text.colours = Colours::read(lines.text(), read.language);
                text.first = (!body.is_end).then_some(1);
                text.written = Some(body.written);
                text.known = Some(body.known);
                text.source = Source::Whole(Log::new(lines, body.written.encoding));
            }
            Body::Large(file) => text.source = Source::Large(Arc::new(file)),
        }
        text
    }

    fn encoding(&self) -> Encoding {
        match &self.source {
            Source::Large(file) => match file.view() {
                View::Lines(encoding) => encoding,
                View::Bytes => Encoding::default(),
            },
            Source::Whole(_) => self
                .written
                .map_or_else(Encoding::default, |is| is.encoding),
        }
    }

    /// The lines, when all of them are in memory.
    fn lines(&self) -> Option<&Lines> {
        match &self.source {
            Source::Whole(log) => Some(log.lines()),
            Source::Large(_) => None,
        }
    }

    /// Whether it is a log or was asked to be followed, so that its lines can be filtered.
    fn is_log(&self) -> bool {
        self.lines().is_some() && (self.kind == Kind::Log || self.follower.is_some())
    }

    fn is_prose(&self) -> bool {
        matches!(self.kind, Kind::Markdown) || self.kind == Kind::Plain && self.language.is_none()
    }

    /// Whether its long lines go on below.
    fn wraps(&self, app: &App) -> bool {
        let options = &app.inspect.options;
        self.can_wrap()
            && if self.is_prose() {
                options.wraps_prose
            } else {
                options.wraps_code
            }
    }

    fn can_wrap(&self) -> bool {
        matches!(self.shaped, Shaped::Nothing) && self.lines().is_some()
    }

    fn follow_it(&mut self, wake: Wake) {
        self.follower = Follower::start(&self.path, self.encoding(), self.known, wake);
    }

    /// Takes in what was written to the file since.
    fn take_news(&mut self) -> bool {
        let Some(news) = self.follower.as_ref().and_then(Follower::take) else {
            return false;
        };
        let Source::Whole(log) = &mut self.source else {
            return false;
        };
        let before = log.lines().len();
        let change = log.add(&news);
        let from = match change {
            Change::Started => {
                self.first = None;
                self.colours = Colours::default();
                self.version = another();
                self.longest.set(0);
                0
            }
            Change::Added { dropped } => {
                if dropped > 0 {
                    self.first = self.first.map(|first| first + dropped);
                    self.colours = Colours::default();
                    self.version = another();
                }
                (before - dropped.min(before)).saturating_sub(1)
            }
        };
        let lines = log.lines();
        let new = widest((from..lines.len()).map(|at| lines.line(at)));
        self.longest.set(self.longest.get().max(new));
        self.filter.update(change, lines);
        if let Some(hunt) = &mut self.hunt {
            hunt.look_again(lines);
        }
        true
    }

    /// Where `end` of a selection on the paper is in the text.
    fn spot(&self, end: &rune::VirtualDocumentEndpoint) -> Option<Spot> {
        let (row, byte) = end_of(end)?;
        let cut = self.laid.borrow().cut(self, row)?;
        let at = cut.start + byte;
        let real = match &self.source {
            Source::Whole(log) => real_byte(log.lines().line(cut.line), at),
            Source::Large(file) => real_byte(&file.line(cut.line as u64)?, at),
        };
        Some(Spot::new(cut.line, real))
    }

    fn selection(&self, range: &VirtualDocumentCopyRange) -> Option<Selection> {
        Some(Selection::new(
            self.spot(range.start())?,
            self.spot(range.end())?,
        ))
    }

    /// The selected text, or nothing when it must be read first.
    fn copy(&mut self, app: &mut App, tx: &mut Tx) -> bool {
        let range = tx.virtual_document_selection().cloned();
        let selection = range.and_then(|range| self.selection(&range));
        let Some(selection) = selection.filter(|selection| !selection.is_empty()) else {
            // Within one row the framework knows it as well as the paper does.
            return false;
        };
        let text = match (&self.source, &self.shaped) {
            (Source::Large(file), _) => {
                let reader = file.reader();
                let read = app.engines.errand(move || reader.text(&selection));
                self.copying = Some(read);
                return true;
            }
            (Source::Whole(log), Shaped::Secrets(secrets)) => {
                secrets.selected(log.lines(), &selection)
            }
            (Source::Whole(log), _) if !self.filter.is_empty() => {
                let (from, to) = selection.ends();
                let lines = log.lines();
                let shown =
                    (0..self.filter.len().unwrap_or(0)).filter_map(|at| self.filter.line(at));
                let parts = shown.filter_map(|line| {
                    let text = lines.line(line);
                    let is_in = (from.line..=to.line).contains(&line);
                    let part = selection.on_line(line, text.len()).filter(|_| is_in)?;
                    text.get(part.bytes)
                });
                parts.collect::<Vec<_>>().join("\n")
            }
            (Source::Whole(log), _) => log.lines().selected(&selection),
        };
        app.notices.say(copied(&text));
        tx.copy(text);
        true
    }

    /// The key of what scrolls.
    fn paper(app: &App, id: Id) -> String {
        let serial = app.inspect.now(id).map_or(0, |now| now.serial);
        Place {
            panel: id,
            serial,
            size: [0.0; 2],
        }
        .key("paper")
    }

    /// Brings a line into view, unless it is.
    fn go_to(&self, app: &mut App, id: Id, line: usize, byte: usize) {
        let laid = self.laid.borrow();
        let row = laid.row_of(self, line, byte);
        let letters = laid.letters(app);
        let (at, high) = (self.at.get(), f64::from(letters.high));
        let top = row as f64 * high;
        let room = f64::from(at.viewport[1]);
        let seen = f64::from(at.offset[1])..f64::from(at.offset[1]) + room - high * 1.5;
        let column = Laid::column(self, line, byte) as f32 * letters.wide;
        let across = at.offset[0]..at.offset[0] + at.viewport[0] - laid.gutter - 40.0;
        let x = if across.contains(&column) || laid.is_wrapped() {
            at.offset[0]
        } else {
            (column - at.viewport[0] * 0.4).max(0.0)
        };
        let y = if seen.contains(&top) {
            f64::from(at.offset[1])
        } else {
            (top - room * 0.4).max(0.0)
        };
        let key = Self::paper(app, id);
        app.inspect
            .then(move |tx| tx.scroll_to_instant_f64(key, f64::from(x), y));
    }

    /// Whether something is looked for in it.
    pub fn is_searched(&self) -> bool {
        self.hunt.is_some()
    }

    /// Takes over what the person did in `old`, the same file before it changed.
    pub fn take_over(&mut self, old: &mut Self) {
        if let (Shaped::Secrets(new), Shaped::Secrets(old)) = (&mut self.shaped, &old.shaped) {
            new.shows_all = old.shows_all;
        }
        if let Some(mut hunt) = old.hunt.take() {
            hunt.look_into(self);
            self.hunt = Some(hunt);
        }
        if let Some(lines) = self.lines().cloned() {
            self.filter.set_query(old.filter.query(), &lines);
        }
    }

    /// How many lines there are, as it is said below.
    fn count(&self) -> String {
        match &self.source {
            Source::Large(file) => match file.lines() {
                (count, true) => say::count(count as usize, "line", "lines"),
                _ => format!("Counting lines… {:.0}%", file.progress() * 100.0),
            },
            Source::Whole(log) => {
                let count = log.lines().len();
                match self.filter.len() {
                    Some(some) => format!(
                        "{} of {}",
                        say::number(some as u64),
                        say::count(count, "line", "lines")
                    ),
                    None if self.first.is_none() => {
                        format!("Last {}", say::count(count, "line", "lines"))
                    }
                    None => say::count(count, "line", "lines"),
                }
            }
        }
    }
}

/// The key of the field that filters the lines of a log.
fn filter_key(id: Id) -> String {
    format!("inspector/{id}/filter")
}

impl Show for Text {
    fn view(&self, app: &App, at: Place) -> El {
        let id = at.panel;
        let bar = self.hunt.as_ref().map(|hunt| {
            let next = move |app: &mut App, on, tx: &mut Tx| {
                app.with_text(id, |text, app| text.next(app, id, on, tx));
            };
            let close = move |app: &mut App, tx: &mut Tx| {
                app.with_text(id, |text, _| text.stop_hunt(tx));
            };
            search::bar(app, at, hunt, false, next, close)
        });
        let high = if bar.is_some() { search::BAR } else { 0.0 };
        let size = [at.size[0], (at.size[1] - high).max(0.0)];
        let note = self.note.as_ref().map(|note| {
            maia_ui::notice(&app.look, &icons::INFO, app.look.colors.quiet, note.clone())
                .pin(None, None, Some(12.0), Some(12.0))
                .max_w((size[0] - 24.0).max(0.0))
        });
        rune::col()
            .size(at.size[0], at.size[1])
            .children(bar)
            .child(
                rune::col()
                    .size(size[0], size[1])
                    .child(self.rows(app, Place { size, ..at }))
                    .children(note),
            )
    }

    fn bar(&self, app: &App, at: Place) -> Vec<El> {
        let look = &app.look;
        let c = &look.colors;
        let id = at.panel;
        let wide = at.size[0];
        let mut parts = Vec::new();
        if self.is_log() && wide > 260.0 {
            let typed = app.inspect.typed(id);
            let field = TextField::new(look, filter_key(id), &typed.filter, "Filter lines")
                .icon(&icons::LIST_FILTER)
                .bare()
                .el(
                    move |app: &mut App| &mut app.inspect.typed_mut(id).filter,
                    move |app: &mut App, _| app.filter_text(id),
                    |_, _| {},
                );
            parts.push(field.grow(1.0).shrink());
            parts.push(line(self.count(), style::META, c.quiet).mr(6.0));
        } else {
            let mut words = self.count();
            if let Shaped::Changes(diff) = &self.shaped {
                let (added, removed) = diff.counts();
                words = format!(
                    "+{} −{}",
                    say::number(added as u64),
                    say::number(removed as u64)
                );
            }
            if wide > 330.0
                && let Some(written) = self.written.filter(|is| is.encoding != Encoding::default())
            {
                words = format!("{words} · {}", written.encoding);
            }
            parts.push(
                line(words, style::META, c.quiet)
                    .grow(1.0)
                    .min_w(0.0)
                    .shrink(),
            );
        }
        let button = |command: Command, icon, label: &str| {
            IconButton::new(look, at.key(label), icon, label)
                .size(24.0)
                .keys(keys::caps(&app.keymap, command))
                .on(self.is_on(app, command) == Some(true))
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    app.panels.focus(id);
                    app.run(command, tx);
                })
                .el()
        };
        if matches!(self.shaped, Shaped::Secrets(_)) {
            parts.push(button(Command::InspectorSource, &icons::EYE, "Show values"));
        }
        if self.can_wrap() {
            parts.push(button(
                Command::InspectorWrap,
                &icons::WRAP_TEXT,
                "Wrap lines",
            ));
        }
        if self.is_log() {
            parts.push(button(
                Command::InspectorFollow,
                &icons::ARROW_DOWN_TO_LINE,
                "Follow",
            ));
        }
        parts
    }

    fn facts(&self, _: &App) -> Vec<Fact> {
        let Some(written) = self.written.filter(|is| is.encoding != Encoding::default()) else {
            return Vec::new();
        };
        vec![Fact::rare("Encoding", written.encoding.to_string())]
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, _: Id, lines: &mut Menu) {
        if matches!(self.shaped, Shaped::Secrets(_)) {
            lines.named(
                app,
                Command::InspectorSource,
                Some(&icons::EYE),
                "Show Values",
            );
        }
        lines
            .named(app, Command::FindInPreview, Some(&icons::SEARCH), "Find")
            .rule()
            .named(app, Command::InspectorLineNumbers, None, "Line Numbers")
            .named(app, Command::InspectorWrap, None, "Wrap Lines");
        if self.repository.is_some() {
            lines.named(app, Command::InspectorBlame, None, "Who Changed Each Line");
        }
        lines.named(app, Command::InspectorFollow, None, "Follow");
        text_sizes(app, lines);
    }

    fn can(&self, command: Command) -> bool {
        match command {
            Command::FindInPreview | Command::InspectorLineNumbers => true,
            Command::EditInPreview => self.lines().is_some() && !self.is_log(),
            Command::InspectorWrap => self.can_wrap() && self.filter.is_empty(),
            Command::InspectorSource => matches!(self.shaped, Shaped::Secrets(_)),
            Command::InspectorBlame => {
                self.repository.is_some()
                    && self.lines().is_some()
                    && matches!(self.shaped, Shaped::Nothing)
            }
            Command::InspectorFollow => self.can_wrap() && self.known.is_some(),
            _ => false,
        }
    }

    fn is_on(&self, app: &App, command: Command) -> Option<bool> {
        match command {
            Command::InspectorLineNumbers => Some(app.inspect.options.numbers),
            Command::InspectorWrap => Some(self.wraps(app)),
            Command::InspectorSource => match &self.shaped {
                Shaped::Secrets(secrets) => Some(secrets.shows_all),
                _ => None,
            },
            Command::InspectorBlame => Some(app.inspect.options.blame),
            Command::InspectorFollow => Some(self.follower.is_some()),
            _ => None,
        }
    }

    fn run(&mut self, app: &mut App, at: Id, command: Command, tx: &mut Tx) {
        let is_prose = self.is_prose();
        let options = &mut app.inspect.options;
        match command {
            Command::InspectorLineNumbers => options.numbers = !options.numbers,
            Command::InspectorWrap if is_prose => options.wraps_prose = !options.wraps_prose,
            Command::InspectorWrap => options.wraps_code = !options.wraps_code,
            Command::InspectorBlame => options.blame = !options.blame,
            Command::InspectorSource => {
                if let Shaped::Secrets(secrets) = &mut self.shaped {
                    secrets.shows_all = !secrets.shows_all;
                }
            }
            Command::InspectorFollow => {
                if self.follower.take().is_none() {
                    self.follow_it(app.engines.bell.wake());
                }
                if self.kind == Kind::Log {
                    options.follows = self.follower.is_some();
                }
            }
            Command::FindInPreview => self.find(app, at),
            _ => {}
        }
        tx.instant();
    }

    fn key(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        let paper = Self::paper(app, at);
        let mods = event.mods;
        if mods.alt {
            return false;
        }
        if mods.ctrl {
            return match &event.key {
                Key::Text(letter) if letter == "c" => self.copy(app, tx),
                Key::Text(letter) if letter == "a" => {
                    tx.select_all_text(paper);
                    true
                }
                _ => false,
            };
        }
        let now = self.at.get();
        let high = self.laid.borrow().letters(app).high;
        match &event.key {
            Key::Escape if self.hunt.is_some() => self.stop_hunt(tx),
            Key::Escape => {
                tx.clear_text_selection();
                app.inspect.focus = None;
            }
            Key::Up => tx.scroll_to_y(paper, now.offset[1] - high),
            Key::Down => tx.scroll_to_y(paper, now.offset[1] + high),
            Key::Left => tx.scroll_to_x(paper, now.offset[0] - high * 2.0),
            Key::Right => tx.scroll_to_x(paper, now.offset[0] + high * 2.0),
            Key::PageUp => tx.scroll_page(paper, -1),
            Key::PageDown => tx.scroll_page(paper, 1),
            Key::Home => tx.scroll_to_instant(paper, 0.0, 0.0),
            Key::End => tx.scroll_to_bottom_instant(paper),
            _ => return false,
        }
        true
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        let mut changed = self.take_news();
        if self.kind == Kind::Log
            && self.follower.is_none()
            && self.known.is_some()
            && app.inspect.options.follows
        {
            self.follow_it(app.engines.bell.wake());
        }
        if let Source::Large(file) = &self.source {
            let count = file.lines();
            let mut laid = self.laid.borrow_mut();
            changed |= laid.counted != count;
            laid.counted = count;
            // Lines that were waited for may be there.
            changed |= std::mem::take(&mut laid.is_waiting);
        }
        changed |= self.poll_blame(app);
        if let Some(hunt) = &mut self.hunt
            && hunt.poll()
        {
            changed = true;
            self.go_to_hit(app, at);
        }
        if let Some(copying) = &self.copying {
            match copying.try_recv() {
                Ok(Copied { text, is_cut }) => {
                    let most = say::size(maia_text::large::MOST_COPIED as u64);
                    app.notices.say(if is_cut {
                        format!("Copied the first {most}")
                    } else {
                        copied(&text)
                    });
                    app.inspect.then(move |tx| tx.copy(text));
                    self.copying = None;
                    changed = true;
                }
                Err(TryRecvError::Disconnected) => self.copying = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        changed
    }

    fn follow(&mut self, mut old: Box<dyn Show>) {
        if let Some(old) = old.as_a_mut::<Self>() {
            self.take_over(old);
        }
    }

    fn keeps_up(&mut self, _: &Subject) -> bool {
        self.follower.is_some()
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        let is_counting = matches!(&self.source, Source::Large(file) if !file.lines().1);
        is_counting
            || self.laid.borrow().is_waiting
            || self.copying.is_some()
            || self.who.as_ref().is_some_and(Who::is_busy)
            || self.hunt.as_ref().is_some_and(Hunt::is_busy)
    }
}

/// The lines of a menu that make the text of previews larger or smaller.
pub(super) fn text_sizes(app: &App, lines: &mut Menu) {
    let change = |by: Option<i32>| {
        move |app: &mut App, tx: &mut Tx| {
            app.inspect.options.enlarge(by);
            tx.instant();
        }
    };
    lines
        .rule()
        .line(
            Item::act("Larger Text").signed(Some(&icons::ZOOM_IN)),
            change(Some(1)),
        )
        .line(
            Item::act("Smaller Text").signed(Some(&icons::ZOOM_OUT)),
            change(Some(-1)),
        );
    if app.inspect.options.step() != 0 {
        lines.line(Item::act("Usual Text Size"), change(None));
    }
}

impl App {
    /// Gives the preview in the panel `id` to `with` when it is a text.
    pub(super) fn with_text(&mut self, id: Id, with: impl FnOnce(&mut Text, &mut Self)) {
        self.with_show(id, |show, app| {
            if let Some(text) = show.as_a_mut::<Text>() {
                with(text, app);
            }
        });
    }

    fn filter_text(&mut self, id: Id) {
        let query = self.inspect.typed(id).filter.text.clone();
        self.with_text(id, |text, _| {
            if let Source::Whole(log) = &text.source {
                text.filter.set_query(&query, log.lines());
                text.version = another();
            }
        });
    }
}
