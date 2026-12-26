//! The preview of a database: its tables, and the rows of one of them.

use maia_base::say;
use maia_text::database::{Database, Kind, Unreadable};
use maia_ui::{hairline, icons, line, style};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx};

use super::grid::Grid;
use super::show::{Place, Show};
use super::wait::{Wait, said};
use crate::app::App;
use crate::panels::Id;
use crate::popup::Lines;

/// The height of one table in the list.
const ROW: f32 = 28.0;
/// From this width on the tables stand beside the rows.
const BESIDE: f32 = 560.0;
/// The width of the tables there.
const SIDE: f32 = 200.0;

/// A database.
pub struct Base {
    database: Database,
    wait: Wait,
    chosen: usize,
    /// Whether the tables were there when it was last looked, and how many of them were counted.
    seen: (bool, usize),
    /// The rows, with the table they are of.
    grid: Option<(usize, Result<Grid, Unreadable>)>,
}

impl Base {
    /// A database that is being read.
    pub fn new(database: Database) -> Self {
        Self {
            database,
            wait: Wait::new(),
            chosen: 0,
            seen: (false, 0),
            grid: None,
        }
    }

    fn count(&self) -> usize {
        let entries = self.database.entries().and_then(Result::ok);
        entries.map_or(0, |entries| entries.len())
    }

    fn choose(&mut self, entry: usize) {
        self.chosen = entry;
        self.wait = Wait::new();
        self.database.show(entry);
    }

    fn step(&mut self, app: &App, at: Id, to: usize, tx: &mut Tx) {
        self.choose(to);
        tx.scroll_into_view_in(app.key_in_show(at, "tables"), format!("t{to}"));
    }

    fn tables(&self, app: &App, at: Place, size: [f32; 2]) -> El {
        let look = &app.look;
        let c = &look.colors;
        let id = at.panel;
        let entries = self.database.entries().and_then(Result::ok);
        let entries = entries.iter().flat_map(|entries| entries.iter());
        let rows = entries.enumerate().map(|(number, entry)| {
            let is_chosen = number == self.chosen;
            let (ink, quiet) = if is_chosen {
                (c.on_selected, c.quiet_on_selected)
            } else {
                (c.ink, c.quiet)
            };
            let icon = match entry.kind {
                Kind::Table => &icons::TABLE,
                Kind::View => &icons::EYE,
            };
            let name = line(entry.name.clone(), style::TEXT, ink).truncate();
            let count = entry.rows.map(say::number);
            let row = rune::row()
                .key(format!("t{number}"))
                .w_full()
                .h(ROW)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(look.corner(style::CONTROL))
                .role("option")
                .label(entry.name.clone())
                .a11y_selected(is_chosen)
                .tab_index(-1)
                .on_press(move |app: &mut App, _: &mut Tx| {
                    if let Some(base) = app.inspect.show_as::<Self>(id) {
                        base.choose(number);
                    }
                })
                .child(rune::icon(icon, 14.0).color(quiet))
                .child(name.min_w(0.0).grow(1.0).shrink())
                .children(count.map(|count| line(count, style::META, quiet)));
            if is_chosen {
                row.fill(c.selected)
            } else {
                row.hover_fill(c.hover)
            }
        });
        rune::col()
            .key(at.key("tables"))
            .size(size[0], size[1])
            .scroll(ScrollSpec::default())
            .px(6.0)
            .py(6.0)
            .role("listbox")
            .label("Tables")
            .children(rows)
    }

    fn rows(&self, app: &App, at: Place) -> El {
        match &self.grid {
            Some((of, Ok(grid))) if *of == self.chosen => grid.view(app, at),
            Some((of, Err(why))) if *of == self.chosen => said(app, at.size, &why.to_string()),
            _ => self.wait.el(app, at.size, "Reading rows…"),
        }
    }
}

impl Show for Base {
    fn view(&self, app: &App, at: Place) -> El {
        let [wide, high] = at.size;
        let count = match self.database.entries() {
            None => return self.wait.el(app, at.size, "Reading the database…"),
            Some(Err(why)) => return said(app, at.size, &why.to_string()),
            Some(Ok(entries)) if entries.is_empty() => return said(app, at.size, "No tables"),
            Some(Ok(entries)) => entries.len(),
        };
        if wide >= BESIDE {
            let size = [wide - SIDE - 1.0, high];
            let line = rune::el().size(1.0, high).fill(app.look.colors.line);
            return rune::row()
                .size(wide, high)
                .child(self.tables(app, at, [SIDE, high]))
                .child(line)
                .child(self.rows(app, Place { size, ..at }));
        }
        let most = (high * 0.4).max(ROW + 12.0);
        let above = (count as f32 * ROW + 12.0).min(most);
        let size = [wide, (high - above - 1.0).max(0.0)];
        rune::col()
            .size(wide, high)
            .child(self.tables(app, at, [wide, above]))
            .child(hairline(&app.look))
            .child(self.rows(app, Place { size, ..at }))
    }

    fn bar(&self, app: &App, _: Place) -> Vec<El> {
        let words = match &self.grid {
            _ if self.database.is_behind() => "Its latest changes are not in it yet".to_owned(),
            Some((of, Ok(grid))) if *of == self.chosen => grid.words(),
            _ => say::count(self.count(), "table", "tables"),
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
        if let Some((_, Ok(grid))) = &mut self.grid
            && (grid.has_choice() || event.mods.ctrl)
        {
            return grid.key(app, at, event, tx);
        }
        let last = self.count().saturating_sub(1);
        match &event.key {
            Key::Up => self.step(app, at, self.chosen.saturating_sub(1), tx),
            Key::Down => self.step(app, at, (self.chosen + 1).min(last), tx),
            Key::Home => self.step(app, at, 0, tx),
            Key::End => self.step(app, at, last, tx),
            // From the list of tables into the rows.
            Key::Right | Key::Enter => {
                if let Some((_, Ok(grid))) = &mut self.grid {
                    grid.begin();
                }
            }
            Key::Escape => app.inspect.focus = None,
            _ => return false,
        }
        true
    }

    fn poll(&mut self, app: &mut App, at: Id) -> bool {
        let Some(entries) = self.database.entries() else {
            return self.wait.poll(app, at);
        };
        let counted = entries.as_ref().map_or(0, |entries| {
            entries.iter().filter(|entry| entry.rows.is_some()).count()
        });
        let seen = std::mem::replace(&mut self.seen, (true, counted));
        let changed = seen != self.seen;
        if entries.is_err() || self.count() == 0 {
            return changed;
        }
        if !seen.0 {
            self.choose(self.chosen.min(self.count() - 1));
        }
        if self.grid.as_ref().is_some_and(|(of, _)| *of == self.chosen) {
            return changed;
        }
        match self.database.rows(self.chosen) {
            None => self.wait.poll(app, at) || changed,
            Some(rows) => {
                let grid = rows.map(|table| Grid::new(table, self.chosen as u64));
                self.grid = Some((self.chosen, grid));
                true
            }
        }
    }

    fn follow(&mut self, mut old: Box<dyn Show>) {
        if let Some(old) = old.as_a_mut::<Self>() {
            self.chosen = old.chosen;
        }
    }

    fn parts(&self) -> Vec<&dyn Show> {
        match &self.grid {
            Some((_, Ok(grid))) => vec![grid],
            _ => Vec::new(),
        }
    }

    fn parts_mut(&mut self) -> Vec<&mut dyn Show> {
        match &mut self.grid {
            Some((_, Ok(grid))) => vec![grid],
            _ => Vec::new(),
        }
    }

    #[cfg(any(test, feature = "pictures"))]
    fn is_busy(&mut self) -> bool {
        match self.database.entries() {
            None => true,
            Some(Err(_)) => false,
            Some(Ok(entries)) => {
                let of = self.grid.as_ref().map(|(of, _)| *of);
                !entries.is_empty() && of != Some(self.chosen)
            }
        }
    }
}
