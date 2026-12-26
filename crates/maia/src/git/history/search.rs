//! The search among the commits: a field above them, and how many it found.

use std::path::Path;
use std::time::Instant;

use maia_base::say;
use maia_git::history::starting_text;
use maia_ui::{IconButton, TextField, icons, line, spinner, style};
use rune::{El, TextEdit, Tx};

use super::History;
use crate::app::App;
use crate::git::page::{self, history_mut, waits};
use crate::git::reader::late;
use crate::panels::Id;

/// The key of the field.
pub fn field_key(id: Id) -> String {
    format!("git/{id}/search")
}

impl History {
    /// Opens the field, which begins with the folder `within` when that is not the top.
    pub fn open_search(&mut self, within: &Path, id: Id, tx: &mut Tx) {
        if self.typed.is_none() {
            self.is_inside = false;
            let mut typed = TextEdit::default();
            if self.file().is_none() {
                typed.insert(&starting_text(within));
            }
            self.browser.search(&typed.text, Instant::now());
            self.typed = Some(typed);
        }
        tx.focus_when_shown(field_key(id), false);
    }

    /// Closes it; every commit is there again. False when it was not open.
    pub(super) fn close_search(&mut self) -> bool {
        if self.typed.take().is_none() {
            return false;
        }
        self.browser.end_search();
        self.known = super::Known::default();
        self.reveals = Some(self.at);
        true
    }

    fn typing(&mut self) {
        let typed = self.typed.as_ref().map(|typed| typed.text.clone());
        self.browser
            .search(&typed.unwrap_or_default(), Instant::now());
    }

    /// "3 commits", as far as they are counted.
    fn found(&self) -> Option<String> {
        self.browser.query()?;
        let log = self.browser.log();
        Some(match (log.len(), log.is_complete()) {
            (0, true) => "No matches".into(),
            (0, false) => return None,
            (many, true) => say::count(many, "commit", "commits"),
            (many, false) => format!("{}+ commits", say::number(many as u64)),
        })
    }

    /// The field, when the search is open.
    pub(super) fn search_bar(&self, app: &App, id: Id) -> Option<El> {
        let look = &app.look;
        let c = &look.colors;
        let typed = self.typed.as_ref()?;
        let log = self.browser.log();
        let looks = self.browser.query().is_some() && !log.is_complete();
        let count = self
            .found()
            .map(|found| line(found, style::META, c.quiet).role("status").pr(4.0));
        let turning = looks.then(|| late(look, spinner(look, 14.0, c.quiet)));
        let close = IconButton::new(
            look,
            format!("git/{id}/search/close"),
            &icons::X,
            "Close the Search",
        )
        .keys(vec!["Esc".into()])
        .size(24.0)
        .on_press(move |app: &mut App| {
            if let Some(history) = history_mut(app, id) {
                history.close_search();
            }
        })
        .el();
        let end = turning.into_iter().chain(count).chain([close]);
        let field = TextField::new(look, field_key(id), typed, "Search the History")
            .hint("Words, author:, path:, after: or a hash")
            .icon(&icons::SEARCH)
            .end(end)
            .el(
                move |app: &mut App| page::field(app, id, page::Field::Search),
                move |app: &mut App, tx: &mut Tx| {
                    if let Some(history) = history_mut(app, id) {
                        history.typing();
                        waits(tx);
                    }
                },
                |_: &mut App, _: &mut Tx| {},
            );
        Some(
            rune::row()
                .w_full()
                .px(12.0)
                .pt(8.0)
                .pb(4.0)
                .child(field.grow(1.0)),
        )
    }
}
