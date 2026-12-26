//! Undo History: what can be taken back, the newest first, under what can be done again.
//!
//! Taking one back takes back all that came after it first: out of order, a file could be put
//! where a later change expects none.

#[cfg(test)]
mod tests;

use maia_base::say;
use maia_config::Command;
use maia_ops::undo::{Row, rows, steps_to};
use maia_ui::{Button, Dialog as Sheet, Kind, hairline, icons, line, style, words};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News};

const ROW: f32 = 46.0;
/// The list at its highest.
const HIGH: f32 = 414.0;

/// Changes that are being taken back or done again, one after the other.
#[derive(Clone, Copy, Debug)]
pub struct Steps {
    again: bool,
    left: usize,
    all: usize,
}

struct History {
    /// The row that is chosen, from the top.
    at: usize,
}

impl History {
    /// The one Undo would take back, or else the one Redo would do again.
    fn first(rows: &[Row]) -> usize {
        let undone = rows.iter().take_while(|row| row.undone).count();
        undone.min(rows.len().saturating_sub(1))
    }

    fn row(&self, app: &App, at: usize, row: &Row, undone: usize) -> El {
        let look = &app.look;
        let c = &look.colors;
        // All that goes with the one that is chosen: from now to there.
        let goes = if self.at < undone {
            at >= self.at && at < undone
        } else {
            at >= undone && at <= self.at
        };
        let ink = if row.undone && !goes { c.quiet } else { c.ink };
        let clock = row.clock(&app.settings.date_format);
        let line_of = rune::row()
            .key(format!("history/{at}"))
            .w_full()
            .h(ROW)
            .px(12.0)
            .gap(12.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("option")
            .label(format!("{}, {}, {clock}", row.label, row.detail))
            .a11y_selected(goes)
            .child(
                rune::col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(line(row.label.clone(), style::TEXT, ink))
                    .child(line(row.detail.clone(), style::META, c.quiet)),
            )
            .child(line(clock, style::META, c.quiet))
            .on_press(move |app: &mut App, tx: &mut Tx| {
                if let Some(it) = app.dialog_as::<Self>() {
                    it.at = at;
                }
                if tx.press_clicks() == 2 {
                    app.go_in_history(at);
                }
            });
        if goes {
            line_of.fill(c.selected)
        } else {
            line_of.hover_fill(c.hover)
        }
    }

    fn list(&self, app: &App, rows: &[Row]) -> El {
        let look = &app.look;
        let undone = rows.iter().take_while(|row| row.undone).count();
        let line_of = |(at, row): (usize, &Row)| {
            // Now is between what can be done again and what can be taken back.
            let now = (at == undone && at > 0).then(|| hairline(look).my(4.0));
            now.into_iter().chain([self.row(app, at, row, undone)])
        };
        let shown = rune::col()
            .w_full()
            .children(rows.iter().enumerate().flat_map(line_of));
        rune::col()
            .key("history/list")
            .w_full()
            .max_h(HIGH)
            .shrink()
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .role("listbox")
            .label("Changes")
            .focusable(true)
            .no_focus_ring()
            .autofocus()
            .child(shown)
    }
}

impl Dialog for History {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let rows = rows(&app.jobs.stack);
        let steps = steps_to(&app.jobs.stack, self.at);
        let label = match steps {
            Some((again, 1)) => (if again { "Redo" } else { "Undo" }).to_owned(),
            Some((again, many)) => {
                format!("{} {many} Changes", if again { "Redo" } else { "Undo" })
            }
            None => "Undo".to_owned(),
        };
        let at = self.at;
        let body = if rows.is_empty() {
            words("Nothing was changed yet.", style::TEXT, look.colors.quiet)
        } else {
            self.list(app, &rows)
        };
        let close = Button::new(look, "history/no", "Close")
            .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
            .el();
        let go = (!rows.is_empty()).then(|| {
            Button::new(look, "history/yes", label)
                .kind(Kind::Main)
                .off(steps.is_none())
                .on_press(move |app: &mut App, _: &mut Tx| app.go_in_history(at))
                .el()
        });
        Sheet::new(look, "history", "Undo History")
            .icon(&icons::HISTORY)
            .about("Taking a change back takes back what came after it first.")
            .width(560.0)
            .body([body])
            .foot(std::iter::once(close).chain(go))
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let last = rows(&app.jobs.stack).len().saturating_sub(1);
        match &event.key {
            Key::Up => self.at = self.at.saturating_sub(1),
            Key::Down => self.at = (self.at + 1).min(last),
            Key::PageUp => self.at = self.at.saturating_sub(8),
            Key::PageDown => self.at = (self.at + 8).min(last),
            Key::Home => self.at = 0,
            Key::End => self.at = last,
            Key::Enter => {
                app.step_in_history(self.at);
                return News::Close;
            }
            _ => return News::None,
        }
        tx.scroll_into_view(format!("history/{}", self.at));
        News::Some
    }
}

impl App {
    /// Shows what can be taken back.
    pub(super) fn show_history(&mut self) {
        let at = History::first(&rows(&self.jobs.stack));
        self.show(History { at });
    }

    /// Another window took back what was on the lists here. What was chosen by its place there is
    /// not what it was.
    pub(crate) fn history_is_less(&mut self) {
        self.files.steps = None;
        self.notices.forget_offers(Command::Undo);
        let at = History::first(&rows(&self.jobs.stack));
        if let Some(it) = self.dialog_as::<History>() {
            it.at = at;
        }
    }

    fn go_in_history(&mut self, at: usize) {
        self.close_dialog();
        self.step_in_history(at);
    }

    /// Takes back or does again all up to the row at `at`.
    pub(super) fn step_in_history(&mut self, at: usize) {
        if let Some((again, steps)) = steps_to(&self.jobs.stack, at) {
            self.files.steps = Some(Steps {
                again,
                left: steps,
                all: steps,
            });
        }
    }

    /// Goes on to the next of them once the one before is over. True when it is all done.
    pub(super) fn poll_steps(&mut self) -> bool {
        let Some(steps) = &mut self.files.steps else {
            return false;
        };
        if self.jobs.stack.is_under_way() {
            return false;
        }
        if steps.left < steps.all && self.jobs.stack.has_rest(steps.again) {
            // The job has said what is in the way. What is older has to wait for it.
            self.files.steps = None;
            return true;
        }
        if steps.left == 0 {
            let steps = *steps;
            self.files.steps = None;
            let changes = say::count(steps.all, "change", "changes");
            let done = if steps.again { "Redid" } else { "Undid" };
            self.notices.say(format!("{done} {changes}"));
            return true;
        }
        steps.left -= 1;
        let again = steps.again;
        let stack = &mut self.jobs.stack;
        let next = if again { stack.redo() } else { stack.undo() };
        match next {
            Some(undoing) => self.start(maia_ops::Task::Undo(undoing), None),
            None => self.files.steps = None,
        }
        true
    }
}
