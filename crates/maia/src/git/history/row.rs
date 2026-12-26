//! A row of the history: the graph, the names on a commit, what it says, whose it is and when.

use maia_base::{say, time};
use maia_git::history::{Commit, Row};
use maia_git::people;
use maia_git::status::Counts;
use maia_ui::{Look, line, spinner, style};
use rune::{El, Span, Tx};

use super::History;
use crate::app::App;
use crate::git::faces::disc;
use crate::git::graph::{self, Node};
use crate::git::naming::short;
use crate::git::page::is_wide;
use crate::git::pills::pills;
use crate::git::reader::{late, refs};
use crate::panels::Id;

/// The height of a row.
pub const HIGH: f32 = 48.0;

impl History {
    pub(super) fn row(&self, app: &App, id: Id, row: usize, width: f32, has_keys: bool) -> El {
        let look = &app.look;
        if self.is_changes(row) {
            return self.changes_row(app, id, row, has_keys);
        }
        let Some(commit) = self.commit_at(row) else {
            let wait = spinner(look, 16.0, look.colors.quiet);
            return rune::row()
                .w_full()
                .h(HIGH)
                .center()
                .child(late(look, wait));
        };
        let refs = refs(commit);
        let is_head = refs
            .iter()
            .any(|it| it.kind == maia_git::history::RefKind::Head);
        let log = self.browser.log();
        let lane = log.row(row - self.above());
        let is_after = self.above() > 0 && row == self.above();
        let node = if is_head {
            Node::Head
        } else if commit.is_merge() && log.is_graph() {
            Node::Merge
        } else {
            Node::Commit
        };
        // Where there is little room the names go before the words do.
        let most = if width < 360.0 { 1 } else { 2 };
        let first = rune::row()
            .w_full()
            .gap(6.0)
            .items_center()
            .children(pills(look, &refs, most))
            .child(self.subject(look, commit));
        let told = format!(
            "{}, by {}, {}, {}",
            commit.subject(),
            commit.author(),
            people::ago(commit.time(), time::now()),
            short(commit.hash())
        );
        let el = self
            .frame(app, id, row, has_keys)
            .label(told)
            .child(graph::row(look, lane, node, is_after, self.lanes, HIGH))
            .child(
                rune::col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(first)
                    .child(self.second(app, commit)),
            );
        let is_marked = self
            .marked
            .as_ref()
            .is_some_and(|it| it.hash == commit.hash());
        if is_marked {
            el.border(1.5, look.colors.accent)
        } else {
            el
        }
        .on_secondary_press(move |app: &mut App, _, tx: &mut Tx| app.commit_menu_at(id, row, tx))
    }

    fn frame(&self, app: &App, id: Id, row: usize, has_keys: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let is_at = self.at == row;
        let ground = match (is_at, has_keys) {
            (true, true) => Some(c.selected),
            (true, false) => Some(c.hover),
            _ => None,
        };
        let wide = is_wide(app, id);
        let frame = rune::row()
            .key(format!("git/{id}/row/{row}"))
            .w_full()
            .h(HIGH)
            .pr(12.0)
            .gap(6.0)
            .items_center()
            .role("option")
            .a11y_selected(is_at)
            .focusable(true)
            .tab_index(-1)
            .no_focus_ring();
        let frame = match ground {
            Some(ground) => frame.fill(ground),
            None => frame.hover_fill(c.hover),
        };
        frame.on_press(move |app: &mut App, tx: &mut Tx| app.commit_pressed(id, row, wide, tx))
    }

    fn changes_row(&self, app: &App, id: Id, row: usize, has_keys: bool) -> El {
        let look = &app.look;
        let c = &look.colors;
        let many = in_words(self.changes);
        self.frame(app, id, row, has_keys)
            .label(format!("Uncommitted changes, {many}"))
            .child(graph::row(
                look,
                Row::default(),
                Node::Uncommitted,
                false,
                self.lanes,
                HIGH,
            ))
            .child(
                rune::col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(line("Uncommitted changes", style::LABEL, c.ink))
                    .child(line(many, style::META, c.quiet)),
            )
    }

    fn subject(&self, look: &Look, commit: Commit<'_>) -> El {
        let c = &look.colors;
        let words = commit.subject();
        if words.is_empty() {
            return line("No message", style::TEXT, c.quiet).shrink().min_w(0.0);
        }
        let marks = self.browser.query().map(|query| query.marks(words));
        hits(look, words, marks.unwrap_or_default())
            .font(style::TEXT)
            .color(c.ink)
            .truncate()
            .shrink()
            .min_w(0.0)
    }

    fn second(&self, app: &App, commit: Commit<'_>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let query = self.browser.query();
        let picture = app
            .git
            .faces
            .of_author(commit.email(), commit.hash(), &self.repository);
        let who = (commit.email(), commit.author());
        let marks = query.map(|query| query.marks_in_author(commit.author()));
        let hash = short(commit.hash());
        let typed = query.map_or(0, |query| query.marks_in_hash(commit));
        let in_hash = (typed > 0).then(|| 0..typed.min(hash.len()));
        rune::row()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(disc(look, picture.as_ref(), who, 16.0))
            .child(
                hits(look, commit.author(), marks.unwrap_or_default())
                    .font(style::META)
                    .color(c.quiet)
                    .truncate()
                    .shrink()
                    .min_w(0.0),
            )
            .child(line(
                format!("\u{b7} {}", people::ago(commit.time(), time::now())),
                style::META,
                c.quiet,
            ))
            .child(rune::el().grow(1.0))
            .child(
                hits(look, hash, in_hash.into_iter().collect())
                    .font(rune::TextStyle {
                        size: 11.5,
                        ..style::CODE.lh(16.0)
                    })
                    .color(c.quiet)
                    .nowrap(),
            )
    }
}

/// "2 staged · 5 not staged", or only how many files where nothing is staged.
fn in_words(changes: Counts) -> String {
    let number = |many: usize| say::number(many as u64);
    let staged = format!("{} staged", number(changes.staged));
    match (changes.staged, changes.unstaged) {
        (0, _) => say::count(changes.paths, "file", "files"),
        (_, 0) => staged,
        (_, unstaged) => format!("{staged} \u{b7} {} not staged", number(unstaged)),
    }
}

/// `words` with a ground under the parts that a search found.
fn hits(look: &Look, words: &str, marks: Vec<std::ops::Range<usize>>) -> El {
    let ground = look.colors.accent.alpha(0.24);
    let spans: Vec<Span> = marks
        .into_iter()
        .map(|part| Span::new(part.start, part.end).bg(ground, 1.0))
        .collect();
    rune::rich(words.to_owned(), spans)
}
