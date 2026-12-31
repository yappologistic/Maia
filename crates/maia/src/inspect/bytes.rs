//! A file that is no text: its bytes as numbers, and beside them as the letters they stand for.
//!
//! Such a file can be larger than any list may be long. So it scrolls by itself, and only the
//! rows in sight are ever made.

use std::cell::{Cell, LazyCell};
use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use maia_base::say;
use maia_config::Command;
use maia_text::large::{Copied, LargeFile, MOST_COPIED, hex, readable};
use maia_text::select::copied;
use maia_ui::{Item, icons};
use rune::{Drag, El, Key, KeyEvent, Phase, TextHighlight, Tx, WheelEvent};

use super::bar;
use super::facts::EDGE;
use super::paper::Letters;
use super::show::{Place, Show};
use super::text::search::{self, Hunt};
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// Between the numbers of the bytes, the bytes and the letters.
const GAP: f32 = 16.0;
/// The width of the bar at the side, and the least height of what is dragged in it.
const BAR: [f32; 2] = [12.0, 28.0];

/// Bytes that are selected: from the one it began at to the one that moves, both in it.
#[derive(Clone, Copy)]
struct Chosen {
    anchor: u64,
    head: u64,
    /// They were selected among the letters.
    is_text: bool,
}

impl Chosen {
    fn range(self) -> Range<u64> {
        self.anchor.min(self.head)..self.anchor.max(self.head) + 1
    }
}

/// How it was drawn last.
#[derive(Clone, Copy, Default)]
struct Drawn {
    letters: Option<Letters>,
    /// Bytes in a row.
    across: u64,
    /// The height that rows are seen in.
    high: f32,
    is_waiting: bool,
}

/// The preview of bytes.
pub struct Bytes {
    file: Arc<LargeFile>,
    /// Points from the top of the first row to the top of what is seen.
    top: f64,
    chosen: Option<Chosen>,
    hunt: Option<Hunt>,
    /// A byte to be brought into sight, once it is known how much is seen.
    wanted: Option<u64>,
    copying: Option<Receiver<Copied>>,
    drawn: Cell<Drawn>,
}

impl Bytes {
    /// Of a file that was opened for its bytes.
    pub fn new(file: LargeFile) -> Self {
        Self {
            file: Arc::new(file),
            top: 0.0,
            chosen: None,
            hunt: None,
            wanted: None,
            copying: None,
            drawn: Cell::default(),
        }
    }

    fn row_high(&self) -> f64 {
        let letters = self.drawn.get().letters;
        letters.map_or(18.0, |letters| f64::from(letters.high))
    }

    /// Bytes in a row.
    fn across(&self) -> u64 {
        self.drawn.get().across.max(1)
    }

    /// Rows that are seen whole.
    fn page(&self) -> u64 {
        ((f64::from(self.drawn.get().high) / self.row_high()) as u64).max(1)
    }

    /// How far down one can go.
    fn most(&self) -> f64 {
        let rows = self.file.size().div_ceil(self.across());
        let all = (rows + 1) as f64 * self.row_high();
        (all - f64::from(self.drawn.get().high)).max(0.0)
    }

    fn scroll_to(&mut self, top: f64) {
        self.top = top.clamp(0.0, self.most());
    }

    /// Brings a byte into sight.
    fn reveal(&mut self, at: u64, to_middle: bool) {
        let high = self.row_high();
        let row = (at / self.across()) as f64 * high;
        let room = f64::from(self.drawn.get().high);
        if row >= self.top && row + high * 1.5 <= self.top + room {
            return;
        }
        let top = if to_middle {
            row - room * 0.4
        } else if row < self.top {
            row
        } else {
            row + high * 1.5 - room
        };
        self.scroll_to(top);
    }

    fn go_to_hit(&mut self) {
        self.wanted = self.hunt.as_ref().and_then(Hunt::line);
        self.go_to_wanted();
    }

    fn go_to_wanted(&mut self) -> bool {
        if self.drawn.get().high <= 0.0 {
            return false;
        }
        let wanted = self.wanted.take();
        if let Some(at) = wanted {
            self.reveal(at, true);
        }
        wanted.is_some()
    }

    /// The column of letters that byte `at` of a row begins in.
    fn column(at: u64) -> usize {
        (at * 3 + at / 8) as usize
    }

    fn rows(&self, app: &App, at: Place) -> El {
        let letters = Letters::of(app);
        let [wide, high] = at.size;
        let digits = format!("{:x}", self.file.size()).len().max(6);
        // A row of 16 takes 49 columns, one of 8 takes 24, and as many letters.
        let columns = letters.columns(wide - 2.0 * EDGE - 2.0 * GAP - BAR[0]);
        let across = if columns >= digits + 49 + 16 { 16 } else { 8 };
        self.drawn.set(Drawn {
            letters: Some(letters),
            across,
            high,
            is_waiting: false,
        });
        let row_high = f64::from(letters.high);
        let first = (self.top / row_high) as u64;
        let many = (f64::from(high) / row_high) as u64 + 2;
        let bytes = first * across..(first + many) * across;
        let ahead = many * across;
        self.file
            .want_bytes(bytes.start.saturating_sub(ahead)..bytes.end + ahead);
        let found = self.hunt.as_ref().and_then(|hunt| hunt.places(&bytes));
        let last = self.file.size().div_ceil(across);
        let rows = (first..(first + many).min(last)).map(|row| {
            let top = (row as f64 * row_high - self.top) as f32 + 8.0;
            self.row(app, row, digits, &letters, found.as_ref())
                .key(format!("r{row}"))
                .pin(Some(0.0), Some(top), None, None)
        });
        let id = at.panel;
        let starts = [
            EDGE + digits as f32 * letters.wide + GAP,
            EDGE + (digits + Self::column(across) - 1) as f32 * letters.wide + 2.0 * GAP,
        ];
        rune::el()
            .key(at.key("bytes"))
            .size(wide, high)
            .clip_soft(0.0)
            .role("document")
            .label("Bytes")
            .cursor(rune::Cursor::Text)
            .on_wheel(move |app: &mut App, wheel: WheelEvent, _: &mut Tx| {
                if wheel.mods.cmd {
                    // That is for the size of the letters.
                    return false;
                }
                let wheel = app.wheel_way(wheel);
                if let Some(bytes) = app.inspect.show_as::<Self>(id) {
                    bytes.scroll_to(bytes.top - f64::from(wheel.dy));
                }
                true
            })
            .on_drag(move |app: &mut App, drag: &mut Drag, tx: &mut Tx| {
                if let Some(bytes) = app.inspect.show_as::<Self>(id) {
                    bytes.drag(drag, starts, &letters, tx.mods().shift);
                }
            })
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.bytes_menu(id, tx))
            .children(rows)
            .children(self.scroll_bar(app, at))
    }

    fn row(
        &self,
        app: &App,
        row: u64,
        digits: usize,
        letters: &Letters,
        found: Option<&(Vec<u64>, u64)>,
    ) -> El {
        let c = &app.look.colors;
        let across = self.across();
        let start = row * across;
        let end = (start + across).min(self.file.size());
        let read = self.file.bytes(start..end);
        if read.is_none() {
            self.drawn.set(Drawn {
                is_waiting: true,
                ..self.drawn.get()
            });
        }
        let read = read.unwrap_or_default();
        let halves: Vec<String> = read.chunks(8).map(hex).collect();
        let mut marks = [Vec::new(), Vec::new()];
        let mut mark = |bytes: Range<u64>, color| {
            let from = bytes.start.max(start) - start;
            let to = bytes
                .end
                .min(start + read.len() as u64)
                .saturating_sub(start);
            if from < to {
                let [numbers, texts] = &mut marks;
                let numbers_end = Self::column(to - 1) + 2;
                numbers.push(plain(Self::column(from)..numbers_end, color));
                texts.push(plain(from as usize..to as usize, color));
            }
        };
        if let Some(chosen) = self.chosen {
            mark(chosen.range(), c.selected);
        }
        if let Some((places, length)) = found {
            let current = self.hunt.as_ref().and_then(Hunt::line);
            let [here, other] = [true, false].map(|is| LazyCell::new(move || c.under_found(is)));
            for &at in places {
                let is = current == Some(at);
                let ink = if is { *here } else { *other };
                mark(at..at + length, ink);
            }
        }
        let [numbers, texts] = marks;
        // On the ground of what was found the quiet ink is lost.
        let ink = if texts.is_empty() { c.quiet } else { c.ink };
        let text = |text: String, ink| rune::text(text).font(letters.font).color(ink).nowrap();
        let wide = Self::column(across).saturating_sub(1) as f32 * letters.wide;
        rune::row()
            .h(letters.high)
            .pl(EDGE)
            .items_center()
            .child(
                text(format!("{start:0digits$x}"), c.faint).w(digits as f32 * letters.wide + GAP),
            )
            .child(
                text(halves.join("  "), c.ink)
                    .text_highlights(numbers)
                    .w(wide + GAP),
            )
            .child(text(readable(&read), ink).text_highlights(texts))
    }

    fn scroll_bar(&self, app: &App, at: Place) -> Option<El> {
        let high = at.size[1];
        let most = self.most();
        if most <= 0.0 {
            return None;
        }
        let share = f64::from(high) / (most + f64::from(high));
        let long = ((share * f64::from(high)) as f32).max(BAR[1]).min(high);
        let free = f64::from(high - long);
        let top = (self.top / most * free) as f32;
        let id = at.panel;
        let c = &app.look.colors;
        let grip = rune::el()
            .key("grip")
            .pin(Some(3.0), Some(top + 2.0), None, None)
            .size(BAR[0] - 6.0, (long - 4.0).max(8.0))
            .radius(3.0)
            .fill(c.faint.alpha(0.6))
            .hover_fill(c.quiet);
        let bar = rune::el()
            .key("bar")
            .pin(None, Some(0.0), Some(0.0), None)
            .size(BAR[0], high)
            .cursor(rune::Cursor::Default)
            .role("scrollbar")
            .label("Place in the file")
            .range_value(self.top, 0.0, most)
            .on_drag(move |app: &mut App, drag: &mut Drag, _: &mut Tx| {
                let Some(bytes) = app.inspect.show_as::<Self>(id) else {
                    return;
                };
                let on_grip = drag.phase == Phase::Down && (top..top + long).contains(&drag.y);
                if drag.phase != Phase::Up && !on_grip && !drag.cancelled() {
                    let by = if drag.phase == Phase::Down {
                        // Beside the grip, its middle comes to the pointer.
                        f64::from(drag.y - long * 0.5 - top)
                    } else {
                        f64::from(drag.dy)
                    };
                    bytes.scroll_to(bytes.top + by / free.max(1.0) * most);
                }
            })
            .child(grip);
        Some(bar)
    }

    fn drag(&mut self, drag: &Drag, starts: [f32; 2], letters: &Letters, goes_on: bool) {
        let [numbers, texts] = starts;
        let across = self.across();
        if drag.phase == Phase::Up || drag.cancelled() {
            return;
        }
        let is_text = match (drag.phase, self.chosen) {
            (Phase::Move, Some(chosen)) => chosen.is_text,
            _ => drag.x >= texts - GAP * 0.5,
        };
        let column = if is_text {
            ((drag.x - texts) / letters.wide).max(0.0) as u64
        } else {
            let column = ((drag.x - numbers) / letters.wide).max(0.0) as u64;
            let half = column / 25;
            half * 8 + ((column - half * 25) / 3).min(7)
        };
        // Beyond the edges it scrolls along.
        let high = self.drawn.get().high;
        if drag.phase == Phase::Move && !(0.0..high).contains(&drag.y) {
            let by = if drag.y < 0.0 { drag.y } else { drag.y - high };
            self.scroll_to(self.top + f64::from(by));
        }
        let y = f64::from(drag.y.clamp(0.0, high) - 8.0) + self.top;
        let row = (y / self.row_high()).max(0.0) as u64;
        let last = self.file.size().saturating_sub(1);
        let at = (row * across + column.min(across - 1)).min(last);
        let anchor = match self.chosen {
            Some(chosen) if goes_on || drag.phase == Phase::Move => chosen.anchor,
            _ => at,
        };
        self.chosen = Some(Chosen {
            anchor,
            head: at,
            is_text,
        });
    }

    fn copy(&mut self, app: &App) -> bool {
        let Some(chosen) = self.chosen else {
            return false;
        };
        let reader = self.file.reader();
        let read = move || reader.bytes(chosen.range(), chosen.is_text);
        self.copying = Some(app.engines.long_errand(read));
        true
    }

    fn choose_all(&mut self) {
        self.chosen = self.file.size().checked_sub(1).map(|head| Chosen {
            anchor: 0,
            head,
            is_text: self.chosen.is_some_and(|chosen| chosen.is_text),
        });
    }

    /// Opens the bar for looking for bytes or for words.
    pub(super) fn find(&mut self, app: &mut App, id: Id) {
        if self.hunt.is_none() {
            let query = app.inspect.typed(id).find.text.clone();
            self.hunt = Some(Hunt::in_file(&self.file, &query));
        }
        search::take_keyboard(app, id);
    }

    /// Looks for something else.
    pub(super) fn hunt_for(&mut self, query: &str) {
        self.hunt = Some(Hunt::in_file(&self.file, query));
        self.go_to_hit();
    }

    fn next(&mut self, id: Id, forward: bool, tx: &mut Tx) {
        if let Some(hunt) = &mut self.hunt {
            hunt.step(forward);
        }
        self.go_to_hit();
        tx.focus(search::field_key(id), false);
    }
}

fn plain(columns: Range<usize>, color: rune::Color) -> TextHighlight {
    let mut mark = TextHighlight::new(columns, color);
    mark.pad = 0.0;
    mark.vpad = 0.0;
    mark.radius = 0.0;
    mark
}

impl Show for Bytes {
    fn view(&self, app: &App, at: Place) -> El {
        let id = at.panel;
        let bar = self.hunt.as_ref().map(|hunt| {
            let next = move |app: &mut App, on, tx: &mut Tx| {
                if let Some(bytes) = app.inspect.show_as::<Self>(id) {
                    bytes.next(id, on, tx);
                }
            };
            let close = move |app: &mut App, tx: &mut Tx| {
                if let Some(bytes) = app.inspect.show_as::<Self>(id) {
                    bytes.hunt = None;
                    tx.blur();
                }
            };
            search::bar(app, at, hunt, false, next, close)
        });
        let high = if bar.is_some() { search::BAR } else { 0.0 };
        rune::col()
            .size(at.size[0], at.size[1])
            .children(bar)
            .child(self.rows(app, at.below(high)))
    }

    fn bar(&self, app: &App, _: Place) -> Vec<El> {
        let words = match self.chosen {
            Some(chosen) => {
                let range = chosen.range();
                let count = say::count((range.end - range.start) as usize, "byte", "bytes");
                format!("{count} at {:#x}", range.start)
            }
            None => say::count(self.file.size() as usize, "byte", "bytes"),
        };
        bar::told(app, words)
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, _: Id, lines: &mut Lines) {
        lines.named(app, Command::FindInPreview, Some(&icons::SEARCH), "Find");
        bar::text_sizes(app, lines);
    }

    fn can(&self, command: Command) -> bool {
        command == Command::FindInPreview
    }

    fn key(&mut self, app: &mut App, _: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        if event.mods.alt {
            return false;
        }
        let ctrl = event.mods.cmd;
        match &event.key {
            Key::Text(letter) if ctrl && letter == "c" => return self.copy(app),
            Key::Text(letter) if ctrl && letter == "a" => {
                self.choose_all();
                return true;
            }
            Key::Escape if self.hunt.is_some() => {
                self.hunt = None;
                tx.blur();
                return true;
            }
            Key::Escape => {
                if self.chosen.take().is_none() {
                    app.inspect.focus = None;
                }
                return true;
            }
            Key::Text(_) => return false,
            _ => {}
        }
        let across = self.across();
        let page = self.page().saturating_sub(1).max(1) * across;
        let last = self.file.size().saturating_sub(1);
        let head = self.chosen.map(|chosen| chosen.head);
        let from = head.unwrap_or_else(|| (self.top / self.row_high()) as u64 * across);
        let to = match &event.key {
            Key::Left => from.saturating_sub(1),
            Key::Right => from + 1,
            Key::Up => from.checked_sub(across).unwrap_or(from),
            Key::Down if from + across <= last => from + across,
            Key::Down => from,
            Key::PageUp => from.checked_sub(page).unwrap_or(from % across),
            Key::PageDown => from + page,
            Key::Home if ctrl => 0,
            Key::End if ctrl => last,
            Key::Home if self.chosen.is_some() => from - from % across,
            Key::End if self.chosen.is_some() => from - from % across + across - 1,
            Key::Home => 0,
            Key::End => last,
            _ => return false,
        };
        let to = to.min(last);
        let anchor = self
            .chosen
            .filter(|_| event.mods.shift)
            .map_or(to, |chosen| chosen.anchor);
        self.chosen = Some(Chosen {
            anchor,
            head: to,
            is_text: self.chosen.is_some_and(|chosen| chosen.is_text),
        });
        self.reveal(to, false);
        true
    }

    fn poll(&mut self, app: &mut App, _: Id) -> bool {
        let mut drawn = self.drawn.get();
        let mut changed = std::mem::take(&mut drawn.is_waiting);
        self.drawn.set(drawn);
        changed |= self.go_to_wanted();
        if self.hunt.as_mut().is_some_and(Hunt::poll) {
            changed = true;
            self.go_to_hit();
        }
        match self.copying.as_ref().map(Receiver::try_recv) {
            Some(Ok(Copied { text, is_cut })) => {
                app.notices.say(if is_cut {
                    format!("Copied the first {}", say::size(MOST_COPIED as u64))
                } else {
                    copied(&text)
                });
                app.inspect.then(move |tx| tx.copy(text));
                self.copying = None;
                changed = true;
            }
            Some(Err(TryRecvError::Disconnected)) => self.copying = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        changed
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        self.drawn.get().is_waiting
            || self.wanted.is_some()
            || self.copying.is_some()
            || self.hunt.as_ref().is_some_and(Hunt::is_busy)
    }
}

impl App {
    fn bytes_menu(&mut self, id: Id, tx: &mut Tx) {
        let mut lines = Lines::new();
        for (label, is_text) in [("Copy as Numbers", false), ("Copy as Text", true)] {
            lines.line(Item::act(label), move |app, _| {
                app.with_show(id, |show, app| {
                    if let Some(bytes) = show.as_a_mut::<Bytes>() {
                        bytes.chosen = bytes.chosen.map(|it| Chosen { is_text, ..it });
                        bytes.copy(app);
                    }
                });
            });
        }
        lines.rule().line(Item::act("Select All"), move |app, _| {
            if let Some(bytes) = app.inspect.show_as::<Bytes>(id) {
                bytes.choose_all();
            }
        });
        self.open_menu(lines, None, tx);
    }
}
