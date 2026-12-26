//! The list of commits.

use maia_ui::{IconButton, Look, empty, icons, line, spinner, style};
use rune::{El, ScrollSpec, Tx};

use super::History;
use super::row::HIGH;
use crate::app::App;
use crate::git::page::{history_mut, history_of};
use crate::git::reader::late;
use crate::panels::Id;

/// Commits asked for past the last one in sight.
const AHEAD: usize = 100;

/// The key of the viewport.
pub fn key(id: Id) -> String {
    format!("git/{id}/commits")
}

/// Rows are known by their commit.
pub(super) fn row_key(history: &History, row: usize) -> String {
    match history.commit_at(row) {
        Some(commit) => commit.hash().to_owned(),
        None if row < history.above() => "changes".into(),
        None => "more".into(),
    }
}

impl History {
    /// The list with what stands above it, in `room`.
    pub fn list(&self, app: &App, id: Id, room: [f32; 2], has_keys: bool) -> El {
        rune::col()
            .size(room[0], room[1])
            .children(self.file_bar(app, id))
            .children(self.search_bar(app, id))
            .child(self.commits(app, id, room[0], has_keys))
    }

    /// Whose history this is, when it is that of one file.
    fn file_bar(&self, app: &App, id: Id) -> Option<El> {
        let look = &app.look;
        let c = &look.colors;
        let file = self.file()?;
        let name = file.file_name().unwrap_or(file.as_os_str());
        let folder = file.parent().filter(|it| !it.as_os_str().is_empty());
        let folder = folder.map(|folder| {
            line(folder.to_string_lossy().into_owned(), style::META, c.quiet)
                .truncate_head()
                .shrink()
                .min_w(0.0)
        });
        let sign = crate::git::reader::sign(file);
        let whole = IconButton::new(
            look,
            format!("git/{id}/whole"),
            &icons::X,
            "Show All Commits",
        )
        .keys(vec!["Esc".into()])
        .on_press(move |app: &mut App| {
            if let Some(history) = history_mut(app, id) {
                history.show_everything();
            }
        })
        .el();
        Some(
            rune::row()
                .w_full()
                .h(44.0)
                .pl(20.0)
                .pr(12.0)
                .gap(8.0)
                .items_center()
                .child(rune::icon(sign.icon, 16.0).color(sign.color(look)))
                .child(
                    line(name.to_string_lossy().into_owned(), style::SECTION, c.ink)
                        .truncate_middle()
                        .role("heading"),
                )
                .children(folder)
                .child(rune::el().grow(1.0))
                .child(whole),
        )
    }

    fn commits(&self, app: &App, id: Id, width: f32, has_keys: bool) -> El {
        let place = rune::col().w_full().grow(1.0).min_h(0.0);
        let log = self.browser.log();
        if self.rows() == 0 {
            return place.child(self.nothing(&app.look));
        }
        let is_more = !log.is_complete();
        let above = self.above();
        let rows = rune::col()
            .key("rows")
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                self.rows() + usize::from(is_more),
                HIGH,
                move |app: &App, row| match history_of(app, id) {
                    Some(history) => row_key(history, row).into(),
                    None => "".into(),
                },
                move |app: &App, row| match history_of(app, id) {
                    // The list names its rows by their commits; a menu opens under a place.
                    Some(history) => {
                        let row = history.row(app, id, row, width, has_keys);
                        rune::row().w_full().child(row)
                    }
                    None => rune::el().h(HIGH),
                },
            )
            .virtual_rows_version((id, self.version))
            .virtual_row_heights(|_: &App, _| HIGH)
            .on_visible_rows(move |app: &mut App, rows| {
                if let Some(history) = history_mut(app, id) {
                    history.page = rows.len().saturating_sub(1).max(1);
                    let last = rows.end.saturating_sub(above);
                    history.browser.log().want(last + AHEAD);
                }
                false
            });
        let trouble = log.trouble().map(|why| {
            rune::row().w_full().px(12.0).pb(8.0).child(maia_ui::notice(
                &app.look,
                &icons::CIRCLE_ALERT,
                app.look.colors.danger,
                why.to_owned(),
            ))
        });
        let list = rune::col()
            .key(key(id))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .py(4.0)
            .role("listbox")
            .label("Commits")
            .child(rows);
        place.child(list).children(trouble)
    }

    /// What is there when no commit is.
    fn nothing(&self, look: &Look) -> El {
        let log = self.browser.log();
        if let Some(why) = log.trouble() {
            let what = "The history can't be read";
            return empty(look, &icons::CIRCLE_ALERT, what, why.to_owned(), None);
        }
        if !log.is_complete() {
            let wait = spinner(look, 18.0, look.colors.quiet).label("Loading");
            return rune::col()
                .w_full()
                .h_full()
                .center()
                .child(late(look, wait));
        }
        let [what, why] = if self.browser.query().is_some() {
            ["No commits match", "Try fewer words, or part of a word"]
        } else if self.file().is_some() {
            ["No commits changed this file", "It is not committed yet"]
        } else {
            ["No commits yet", "The first one will be here"]
        };
        let icon = if self.browser.query().is_some() {
            &icons::SEARCH
        } else {
            &icons::GIT_COMMIT_HORIZONTAL
        };
        empty(look, icon, what, why, None)
    }

    pub(super) fn pressed(&mut self, row: usize) {
        self.choose(row);
        self.is_inside = false;
        self.open_reader();
    }

    /// Whether the row `row` is that of what is not committed.
    pub(super) fn is_changes(&self, row: usize) -> bool {
        self.has_changes_row() && row == 0
    }
}

impl App {
    pub(super) fn commit_pressed(&mut self, id: Id, row: usize, is_wide: bool, tx: &mut Tx) {
        let Some(history) = history_mut(self, id) else {
            return;
        };
        if history.is_changes(row) {
            history.choose(row);
            return self.show_changes(id, tx);
        }
        history.pressed(row);
        // In a narrow panel the commit comes in place of the list.
        history.is_inside = !is_wide;
    }
}
