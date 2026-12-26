//! How two files differ, line by line.

#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use maia_base::say;
use maia_base::work::Cancel;
use maia_text::diff::Kind as Line;
use maia_text::diff::{self, Diff, Row};
use maia_ui::{IconButton, Look, Segments, empty, hairline, icons, line, spinner, style, words};
use rune::{Align, Color, El, Icon, KeyEvent, ScrollPos, Tx};

use crate::app::App;
use crate::dialog::News;
use crate::inspect::paper::{Letters, Paper, scroll_key};
use crate::page::{Page, buttons};
use crate::panel::Panel;
use crate::panels::Id;

/// Below this width two sides have no room beside each other.
const NARROW: f32 = 640.0;

struct Read {
    diff: Diff,
    /// The lines side by side.
    sides: Vec<Row>,
    /// Columns of the longest line.
    longest: usize,
}

/// The page.
struct Differs {
    old: PathBuf,
    new: PathBuf,
    read: Option<Result<Read, String>>,
    reading: Receiver<Result<Read, String>>,
    cancel: Cancel,
    /// Counts the times the files were turned round, so that no row of before stays.
    turn: u64,
    at: Cell<ScrollPos>,
}

impl Drop for Differs {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn read(app: &App, old: &Path, new: &Path, cancel: &Cancel) -> Receiver<Result<Read, String>> {
    let (old, new) = (old.to_path_buf(), new.to_path_buf());
    let (tools, cancel) = (app.engines.around.tools.clone(), cancel.clone());
    app.engines.long_errand(move || {
        let diff = diff::compare(&old, &new, &tools, &cancel).map_err(|why| why.to_string())?;
        let text = diff.text();
        let columns = |at| maia_base::text::columns_of(text.line(at));
        Ok(Read {
            sides: diff.sides(),
            longest: (0..text.len()).map(columns).max().unwrap_or(0),
            diff,
        })
    })
}

/// How the ground of a line is tinted, and its letters.
fn colours(look: &Look, kind: Line) -> (Option<Color>, Color) {
    let c = &look.colors;
    match kind {
        Line::Added => (Some(c.good.alpha(0.14)), c.ink),
        Line::Removed => (Some(c.danger.alpha(0.12)), c.ink),
        Line::Hunk => (Some(c.accent.alpha(0.07)), c.accent_text),
        Line::Same => (None, c.ink),
        Line::Head | Line::Remark => (None, c.quiet),
    }
}

impl Read {
    fn text(&self, look: &Look, letters: &Letters, at: usize) -> El {
        let (_, ink) = colours(look, self.diff.kind(at));
        rune::text(maia_text::lines::shown(self.diff.text().line(at)).into_owned())
            .font(letters.font)
            .color(ink)
            .nowrap()
            .selectable(true)
    }

    fn number(look: &Look, letters: &Letters, number: Option<u32>, wide: f32) -> El {
        rune::text(number.map(|it| it.to_string()).unwrap_or_default())
            .font(letters.smaller(0.9))
            .color(look.colors.quiet)
            .align(Align::End)
            .nowrap()
            .w(wide)
            .a11y_hidden()
    }

    /// The width of a line number.
    fn numbers(&self, letters: &Letters) -> f32 {
        let last = (0..self.diff.text().len()).rev().take(8);
        let most = last.filter_map(|at| {
            let (old, new) = self.diff.numbers(at);
            old.max(new)
        });
        let most = most.max().unwrap_or(1).max(100);
        (most.ilog10() + 1) as f32 * letters.wide
    }

    /// A line of the one list of all changes.
    fn row(&self, look: &Look, letters: &Letters, at: usize) -> El {
        let wide = self.numbers(letters);
        let (old, new) = self.diff.numbers(at);
        let (ground, _) = colours(look, self.diff.kind(at));
        let row = rune::row()
            .w_full()
            .h(letters.high)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .child(Self::number(look, letters, old, wide))
            .child(Self::number(look, letters, new, wide))
            .child(self.text(look, letters, at));
        match ground {
            Some(color) => row.fill(color),
            None => row,
        }
    }

    /// A line of both files beside each other.
    fn pair(&self, look: &Look, letters: &Letters, at: usize) -> El {
        let (old, new) = match self.sides.get(at) {
            Some(Row::Heading(at)) => return self.row(look, letters, *at),
            Some(Row::Lines(old, new)) => (*old, *new),
            None => return rune::el(),
        };
        let wide = self.numbers(letters);
        let half = |at: Option<usize>, is_new: bool| {
            let half = rune::row()
                .h(letters.high)
                .flex_basis(0.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .clip_x();
            let Some(at) = at else {
                return half.fill(look.colors.desk);
            };
            let numbers = self.diff.numbers(at);
            let number = if is_new { numbers.1 } else { numbers.0 };
            let half = half
                .child(Self::number(look, letters, number, wide))
                .child(self.text(look, letters, at).truncate().shrink().min_w(0.0));
            match colours(look, self.diff.kind(at)).0 {
                Some(color) => half.fill(color),
                None => half,
            }
        };
        rune::row()
            .w_full()
            .h(letters.high)
            .child(half(old, false))
            .child(rune::el().w(1.0).h_full().fill(look.colors.line))
            .child(half(new, true))
    }
}

impl Differs {
    fn lines(&self, app: &App, id: Id, read: &Read, size: [f32; 2], side: bool) -> El {
        let letters = Letters::of(app);
        let text = (read.longest + 1) as f32 * letters.wide;
        let numbers = read.numbers(&letters);
        let (rows, wide) = if side {
            // Beside each other long lines are cut. The one list has them whole.
            (read.sides.len(), size[0])
        } else {
            (read.diff.text().len(), 2.0 * numbers + 40.0 + text)
        };
        let paper = Paper {
            key: self.paper(id),
            label: "What is different",
            size,
            rows,
            high: letters.high,
            wide,
            pad: 0.0,
            version: 2 * self.turn + u64::from(side),
            at_end: false,
            head: None,
        };
        let row = move |app: &App, at: usize| {
            let read = app
                .page_ref::<Self>(id)
                .and_then(|it| it.read.as_ref()?.as_ref().ok());
            let Some(read) = read else { return rune::el() };
            let letters = Letters::of(app);
            if side {
                read.pair(&app.look, &letters, at)
            } else {
                read.row(&app.look, &letters, at)
            }
        };
        let moved = move |app: &mut App, at| {
            if let Some(it) = app.page_ref::<Self>(id) {
                it.at.set(at);
            }
        };
        paper.el(row, moved).selection_group(true).role("document")
    }

    /// The key of what scrolls.
    fn paper(&self, id: Id) -> String {
        format!("differs/{id}/lines/{}", self.turn)
    }

    /// The names of both, what it comes to, and the ways to look at it.
    fn head(&self, app: &App, id: Id, wide: f32, side: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let ways = (wide >= NARROW).then(|| {
            Segments::new(
                look,
                "differs/way",
                "How the lines are shown",
                ["One List", "Side by Side"],
                usize::from(side),
            )
            .el(|app: &mut App, at, _: &mut Tx| {
                app.settings.diff_side = at == 1;
                app.keep_settings();
            })
        });
        let turn = IconButton::new(
            look,
            "differs/turn",
            &icons::ARROW_UP_DOWN,
            "Swap the Files",
        )
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.in_page(id, |it: &mut Self, app| {
                std::mem::swap(&mut it.old, &mut it.new);
                it.reading = read(app, &it.old, &it.new, &it.cancel);
                it.turn += 1;
                News::Some
            });
        })
        .el();
        let about = self.about();
        let words = rune::col()
            .grow(1.0)
            .min_w(0.0)
            .shrink()
            .child(line(self.title(), style::LABEL, c.ink).truncate_middle())
            .children((!about.is_empty()).then(|| line(about, style::META, c.quiet)));
        rune::row()
            .w(wide)
            .h(style::TOOLS)
            .px(12.0)
            .gap(8.0)
            .items_center()
            .child(rune::icon(&icons::GIT_COMPARE, 16.0).color(c.quiet))
            .child(words)
            .children(ways)
            .child(turn)
            .children(buttons(app, id))
    }

    /// What it comes to.
    fn about(&self) -> String {
        let folder = |path: &Path| path.parent().map(Path::to_path_buf);
        match &self.read {
            Some(Ok(read)) if !read.diff.is_empty() => {
                let (added, removed) = read.diff.counts();
                let lines = |n: usize| say::count(n, "line", "lines");
                let said = format!("{} added, {} removed", lines(added), lines(removed));
                match read.diff.note() {
                    Some(note) => format!("{said}. {note}"),
                    None => said,
                }
            }
            _ if folder(&self.old) != folder(&self.new) => "Files of two folders".into(),
            _ => String::new(),
        }
    }
}

impl Page for Differs {
    fn title(&self) -> String {
        diff::title(&self.old, &self.new)
    }

    fn icon(&self) -> &'static Icon {
        &icons::GIT_COMPARE
    }

    fn stands_aside(&self) -> bool {
        true
    }

    fn view(&self, app: &App, panel: &Panel, size: [f32; 2]) -> El {
        let look = &app.look;
        let c = &look.colors;
        let id = panel.id;
        let room = [size[0], (size[1] - style::TOOLS - 1.0).max(0.0)];
        let side = app.settings.diff_side && size[0] >= NARROW;
        let blank = |el: El| rune::col().size(room[0], room[1]).center().child(el);
        let body = match &self.read {
            None => blank(spinner(look, 20.0, c.faint)),
            Some(Err(why)) => blank(words(why.clone(), style::TEXT, c.quiet).px(24.0)),
            Some(Ok(read)) if read.diff.is_empty() => blank(empty(
                look,
                &icons::CIRCLE_CHECK,
                "The files are the same",
                "Not a byte of them differs.",
                None,
            )),
            Some(Ok(read)) => self.lines(app, id, read, room, side),
        };
        rune::col()
            .size(size[0], size[1])
            .fill(c.sheet)
            .child(self.head(app, id, size[0], side))
            .child(hairline(look))
            .child(body)
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let paper = self.paper(app.panels.active());
        let high = Letters::of(app).high;
        if scroll_key(event, &paper, self.at.get(), high, tx) {
            News::Some
        } else {
            News::None
        }
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        match self.reading.try_recv() {
            Ok(read) => {
                self.read = Some(read);
                News::Some
            }
            Err(_) => News::None,
        }
    }

    #[cfg(any(test, feature = "pictures"))]
    fn rests(&mut self, _: &mut App) -> bool {
        if let Ok(read) = self.reading.try_recv() {
            self.read = Some(read);
        }
        self.read.is_some()
    }
}

impl App {
    /// Shows how the two files that are chosen differ.
    pub(super) fn compare_files(&mut self) {
        const WHY: &str = "Choose two files to compare";
        let Some(files) = self.files_on_disk(WHY) else {
            return;
        };
        let [old, new] = files.as_slice() else {
            return self.notices.say(WHY);
        };
        let cancel = Cancel::new();
        let reading = read(self, old, new, &cancel);
        self.open_page(Differs {
            old: old.clone(),
            new: new.clone(),
            read: None,
            reading,
            cancel,
            turn: 0,
            at: Cell::default(),
        });
    }
}
