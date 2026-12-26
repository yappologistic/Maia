//! Data as a tree of keys and values that can be folded.

use std::cell::Cell;

use maia_base::say;
use maia_text::select::{Place as Spot, Selection, copied};
use maia_text::tree::{Kind, Part, Step, Tree};
use maia_ui::{Item, icons, line, style};
use rune::{ColorSpan, El, Key, KeyEvent, ScrollPos, Tx};

use super::facts::EDGE;
use super::paper::scroll_key;
use super::paper::{Letters, Paper, end_of};
use super::show::{Place, Show};
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// How much further in each step stands.
const STEP: f32 = 16.0;
/// Room for the sign that folds.
const SIGN: f32 = 16.0;
/// The width that is made for the text of a row, in letters.
const LONGEST: usize = 240;

/// The preview of a file of data.
pub struct Values {
    tree: Tree,
    /// The value that was gone to.
    picked: Option<u32>,
    /// Another number whenever something is folded.
    version: u64,
    longest: usize,
    at: Cell<ScrollPos>,
}

impl Values {
    /// Of a file that was taken apart.
    pub fn new(tree: Tree) -> Self {
        let mut values = Self {
            tree,
            picked: None,
            version: 0,
            longest: 0,
            at: Cell::default(),
        };
        values.measure();
        values
    }

    /// Looks for the longest row. Only so many are looked at.
    fn measure(&mut self) {
        let rows = self.tree.rows().iter().take(2000);
        let long = rows.map(|node| self.tree.row(*node).text.chars().count());
        self.longest = long.max().unwrap_or(0).min(LONGEST);
        self.version += 1;
    }

    fn toggle(&mut self, node: u32) {
        self.tree.toggle(node);
        self.measure();
    }

    fn row(&self, app: &App, id: Id, row: usize, letters: &Letters) -> Option<El> {
        let look = &app.look;
        let c = &look.colors;
        let node = *self.tree.rows().get(row)?;
        let about = self.tree.row(node);
        let mut spans: Vec<ColorSpan> = Vec::new();
        for (bytes, part) in &about.parts {
            let color = match part {
                Part::Key => c.code.property,
                Part::Count => c.quiet,
                Part::Value(Kind::Text) => c.code.string,
                Part::Value(Kind::Number | Kind::Date) => c.code.number,
                Part::Value(Kind::Boolean | Kind::Null) => c.code.keyword,
                Part::Value(Kind::Map | Kind::List) => c.ink,
            };
            spans.push(ColorSpan::new(bytes.start as u32, bytes.end as u32, color));
        }
        let sign = match about.is_open {
            Some(true) => Some(&icons::CHEVRON_DOWN),
            Some(false) => Some(&icons::CHEVRON_RIGHT),
            None => None,
        };
        let fold = move |app: &mut App, _: &mut Tx| {
            if let Some(values) = app.inspect.show_as::<Self>(id) {
                values.toggle(node);
            }
        };
        let sign = rune::row()
            .size(SIGN, letters.high)
            .center()
            .children(sign.map(|sign| rune::icon(sign, 12.0).color(c.faint)));
        let sign = if about.is_open.is_some() {
            sign.on_press(fold).tab_index(-1).a11y_hidden()
        } else {
            sign
        };
        let is_picked = self.picked == Some(node);
        let words = rune::text(about.text.clone())
            .key("t")
            .font(letters.font)
            .color(c.ink)
            .nowrap()
            .selectable(true)
            .color_spans_shared(std::rc::Rc::from(spans));
        let mut el = rune::row()
            .w_full()
            .h(letters.high)
            .pl(EDGE - 6.0 + f32::from(about.depth) * STEP)
            .items_center()
            .role("treeitem")
            .label(about.text)
            .a11y_selected(is_picked)
            .on_pressing_change(move |app: &mut App, down, _: &mut Tx| {
                if let Some(values) = app.inspect.show_as::<Self>(id).filter(|_| down) {
                    values.picked = Some(node);
                }
            })
            .on_double_press(fold)
            .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.value_menu(id, node, tx))
            .child(sign)
            .child(words);
        if let Some(open) = about.is_open {
            el = el.expanded(open);
        }
        Some(if is_picked {
            el.fill(c.selected)
        } else {
            el.hover_fill(c.hover)
        })
    }

    fn copy(&self, app: &mut App, tx: &mut Tx) -> bool {
        let spot = |end: &rune::VirtualDocumentEndpoint| {
            let (row, byte) = end_of(end)?;
            let node = *self.tree.rows().get(row)?;
            Some(Spot::new(node as usize, byte))
        };
        let range = tx.virtual_document_selection();
        let selection =
            range.and_then(|range| Some(Selection::new(spot(range.start())?, spot(range.end())?)));
        let text = match (
            selection.filter(|selection| !selection.is_empty()),
            self.picked,
        ) {
            (Some(selection), _) => self.tree.selected(&selection),
            (None, Some(node)) => self.tree.text_of(node),
            (None, None) => return false,
        };
        app.notices.say(copied(&text));
        tx.copy(text);
        true
    }
}

impl Show for Values {
    fn view(&self, app: &App, at: Place) -> El {
        let letters = Letters::of(app);
        let id = at.panel;
        let deepest = 12.0 * STEP;
        let paper = Paper {
            key: at.key("tree"),
            label: "Values",
            size: at.size,
            rows: self.tree.rows().len(),
            high: letters.high,
            wide: self.longest as f32 * letters.wide + deepest,
            pad: 8.0,
            version: self.version,
            head: None,
            at_end: false,
        };
        let row = move |app: &App, row: usize| {
            let values = app.inspect.show(id).and_then(|show| show.as_a::<Self>());
            values
                .and_then(|values| values.row(app, id, row, &letters))
                .unwrap_or_else(rune::el)
        };
        let moved = move |app: &mut App, pos: ScrollPos| {
            if let Some(values) = app.inspect.show_as::<Self>(id) {
                values.at.set(pos);
            }
        };
        let tree = paper.el(row, moved).selection_group(true).role("tree");
        // The whole tree is one stop of the keyboard, and its arrows go through the rows.
        tree.focusable(true)
            .on_focus_change(move |app: &mut App, is_here: bool, _: &mut Tx| {
                if is_here {
                    app.panels.focus(id);
                    app.inspect.focus = Some(id);
                }
            })
    }

    fn bar(&self, app: &App, _: Place) -> Vec<El> {
        let words = match self.picked {
            Some(node) => self.tree.path(node),
            None => self
                .tree
                .note()
                .unwrap_or_else(|| say::count(self.tree.rows().len(), "row", "rows")),
        };
        let words = line(words, style::META, app.look.colors.quiet);
        vec![words.grow(1.0).min_w(0.0).shrink()]
    }

    fn has_letters(&self) -> bool {
        true
    }

    fn menu(&self, app: &App, _: Id, lines: &mut Lines) {
        super::text::text_sizes(app, lines);
    }

    fn key(&mut self, app: &mut App, at: Id, event: &KeyEvent, tx: &mut Tx) -> bool {
        let key = app.key_in_show(at, "tree");
        if event.mods.ctrl {
            return match &event.key {
                Key::Text(letter) if letter == "c" => self.copy(app, tx),
                Key::Text(letter) if letter == "a" => {
                    tx.select_all_text(key);
                    true
                }
                _ => false,
            };
        }
        let step = match &event.key {
            Key::Up => Step::Up,
            Key::Down => Step::Down,
            Key::Left => Step::Out,
            Key::Right => Step::In,
            Key::PageUp => Step::PageUp,
            Key::PageDown => Step::PageDown,
            Key::Home => Step::First,
            Key::End => Step::Last,
            Key::Enter => {
                if let Some(node) = self.picked {
                    self.toggle(node);
                }
                return true;
            }
            Key::Escape => {
                tx.clear_text_selection();
                if self.picked.take().is_none() {
                    app.inspect.focus = None;
                }
                return true;
            }
            _ => return false,
        };
        let high = Letters::of(app).high;
        let Some(node) = self.picked else {
            // The first press only shows where the keyboard is.
            let row = (self.at.get().offset[1] / high) as usize;
            self.picked = self.tree.rows().get(row).copied();
            return self.picked.is_some() || scroll_key(event, &key, self.at.get(), high, tx);
        };
        let before = self.tree.rows().len();
        let node = self.tree.step(node, step);
        self.picked = Some(node);
        if self.tree.rows().len() != before {
            self.measure();
        }
        if let Some(row) = self.tree.row_of(node) {
            reveal(&key, row, high, self.at.get(), tx);
        }
        true
    }

    fn follow(&mut self, mut old: Box<dyn Show>) {
        if let Some(old) = old.as_a_mut::<Self>() {
            let is_there = |node: &u32| self.tree.row_of(*node).is_some();
            self.picked = old.picked.filter(is_there);
        }
    }
}

/// Scrolls so far that a row of a paper is in sight.
pub(super) fn reveal(key: &str, row: usize, high: f32, at: ScrollPos, tx: &mut Tx) {
    let top = row as f32 * high;
    let bottom = top + high + 16.0;
    if top < at.offset[1] {
        tx.scroll_to_instant(key, at.offset[0], top);
    } else if bottom > at.offset[1] + at.viewport[1] {
        tx.scroll_to_instant(key, at.offset[0], bottom - at.viewport[1]);
    }
}

impl App {
    fn value_menu(&mut self, id: Id, node: u32, tx: &mut Tx) {
        let Some(values) = self.inspect.show_as::<Values>(id) else {
            return;
        };
        values.picked = Some(node);
        let (path, text) = (values.tree.path(node), values.tree.text_of(node));
        let folds = values.tree.row(node).is_open;
        let mut lines = Lines::new();
        lines
            .line(
                Item::act("Copy Value").signed(Some(&icons::COPY)),
                move |app, tx| {
                    app.notices.say(copied(&text));
                    tx.copy(text.clone());
                },
            )
            .line(Item::act("Copy Path"), move |app, tx| {
                app.notices.say(format!("Copied {path}"));
                tx.copy(path.clone());
            });
        if let Some(open) = folds {
            let label = if open { "Fold" } else { "Unfold" };
            lines.rule().line(Item::act(label), move |app, _| {
                if let Some(values) = app.inspect.show_as::<Values>(id) {
                    values.toggle(node);
                }
            });
        }
        self.open_menu(lines, None, tx);
    }
}
