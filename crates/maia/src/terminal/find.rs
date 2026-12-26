//! The search in what the terminal printed: its field in the head, and what it does.

use maia_term::Search;
use maia_ui::{IconButton, TextField, icons, line, style};
use rune::{El, TextEdit, Tx};

use super::{FIND, Terminal};
use crate::app::App;

/// How wide the field is with its buttons, where there is room for more beside it.
pub(super) const WIDE: f32 = 330.0;

impl App {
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
    pub(super) fn terminal_query(&mut self) {
        let Terminal { shells, find, .. } = &mut self.terminal;
        if let (Some(shell), Some(edit)) = (shells.shown(), find) {
            shell
                .search
                .get_or_insert_with(Search::default)
                .set_query(edit.text.as_str());
        }
        self.terminal.stale = true;
    }

    pub(super) fn step_terminal_search(&mut self, forward: bool) {
        if let Some(shell) = self.terminal.shells.shown() {
            shell.step_search(forward);
        }
        self.terminal.stale = true;
    }
}

/// The field to search what was printed, with how many times it is there.
pub(super) fn field(app: &App, alone: bool, steps: bool) -> El {
    let look = &app.look;
    let c = &look.colors;
    let Some(edit) = &app.terminal.find else {
        return rune::el();
    };
    let shell = app.terminal.shells.front();
    let found = shell.and_then(|shell| shell.search.as_ref());
    let none = found.is_none_or(|search| search.matches().is_empty());
    let count = found
        .filter(|search| !search.query().is_empty())
        .map(|search| {
            line(
                search.count(),
                style::SMALL,
                if none { c.danger } else { c.quiet },
            )
            .key("terminal/count")
            .role("status")
        });
    let step = |key: &str, icon, label: &str, forward: bool| {
        IconButton::new(look, format!("terminal/{key}"), icon, label)
            .size(24.0)
            .off(none)
            .on_press(move |app: &mut App, _: &mut Tx| app.step_terminal_search(forward))
            .el()
    };
    let field = TextField::new(look, FIND, edit, "Find in terminal")
        .icon(&icons::SEARCH)
        .end(count)
        .el(
            |app: &mut App| match &mut app.terminal.find {
                Some(edit) => edit,
                None => &mut app.input.nowhere,
            },
            |app: &mut App, _: &mut Tx| app.terminal_query(),
            |_: &mut App, _: &mut Tx| {},
        );
    let field = rune::row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(field.grow(1.0).shrink().h(26.0));
    let steps = steps.then(|| {
        [
            step("before", &icons::CHEVRON_UP, "Match before", false),
            step("next", &icons::CHEVRON_DOWN, "Next match", true),
        ]
    });
    let row = rune::row()
        .key("terminal/searching")
        .gap(2.0)
        .items_center()
        .child(field)
        .children(steps.into_iter().flatten())
        .child(
            IconButton::new(
                look,
                "terminal/unsearch",
                &icons::WINDOW_CLOSE,
                "End search",
            )
            .size(24.0)
            .on_press(|app: &mut App, tx: &mut Tx| app.end_terminal_search(tx))
            .el(),
        )
        .child(rune::el().size(1.0, 16.0).mx(4.0).fill(c.line));
    if alone {
        row.grow(1.0).shrink().min_w(0.0)
    } else {
        row.w(WIDE)
    }
}
