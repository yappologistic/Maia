//! The message of the commit, and what was stopped part way.

use maia_base::say;
use maia_ui::{Button, Kind, Look, TextField, icons, line, style, switch, text_area, words};
use rune::{Color, El, Tx};

use super::Changes;
use super::deeds::Deed;
use crate::app::App;
use crate::git::page::{self, Field, changes_mut};
use crate::panels::Id;

/// The key of the field of the summary.
pub fn summary_key(id: Id) -> String {
    format!("git/{id}/summary")
}

impl Changes {
    /// The fields and what makes the commit.
    pub(super) fn message(&self, app: &App, id: Id) -> El {
        let look = &app.look;
        let c = &look.colors;
        let is_amending = self.page.draft.is_amending();
        let summary = TextField::new(look, summary_key(id), &self.summary, "Summary").el(
            move |app: &mut App| page::field(app, id, Field::Summary),
            move |app: &mut App, _: &mut Tx| app.message_typed(id),
            |_: &mut App, _: &mut Tx| {},
        );
        let body = text_area(
            look,
            &format!("git/{id}/body"),
            &self.body,
            "Description",
            [54.0, 140.0],
            move |app: &mut App| page::field(app, id, Field::Body),
            move |app: &mut App, _: &mut Tx| app.message_typed(id),
        );
        let has_commit = self.page.work().is_some_and(|work| work.head.is_some());
        let amend = has_commit.then(|| {
            rune::row()
                .gap(8.0)
                .items_center()
                .shrink()
                .min_w(0.0)
                .child(switch(
                    look,
                    format!("git/{id}/amend"),
                    "Amend the last commit",
                    is_amending,
                    move |app: &mut App, on, _: &mut Tx| {
                        if let Some(changes) = changes_mut(app, id) {
                            changes.page.amend(on);
                            changes.take_message();
                        }
                    },
                ))
                .child(line("Amend the last commit", style::TEXT, c.ink).a11y_hidden())
        });
        let help = self.can_commit().err().unwrap_or("Commit what is staged");
        let commit = Button::new(
            look,
            format!("git/{id}/commit"),
            if is_amending { "Amend" } else { "Commit" },
        )
        .kind(Kind::Main)
        .off(self.can_commit().is_err())
        .busy(app.git.changes.is_busy(self.repository.root()))
        .help(help, vec!["Ctrl".into(), "Enter".into()])
        .on_press(move |app: &mut App, _: &mut Tx| app.do_with_changes(id, Deed::Commit))
        .el();
        rune::col()
            .w_full()
            .px(12.0)
            .pt(12.0)
            .pb(8.0)
            .gap(8.0)
            .child(summary)
            .child(body)
            .child(
                rune::row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .children(amend)
                    .child(rune::el().grow(1.0))
                    .child(commit),
            )
    }

    /// What was stopped part way, and the ways on.
    pub(super) fn stopped(&self, app: &App, id: Id) -> Option<El> {
        let look = &app.look;
        let c = &look.colors;
        let work = self.page.work()?;
        let doing = work.doing?;
        let left = work.in_conflict();
        let what = match left {
            0 => "Nothing is left in conflict".to_owned(),
            left => format!("{} in conflict", say::count(left, "file", "files")),
        };
        let button = |deed, name: &str, kind| {
            Button::new(look, format!("git/{id}/{name}"), name)
                .kind(kind)
                .on_press(move |app: &mut App, _: &mut Tx| app.do_with_changes(id, deed))
        };
        let skip = doing
            .can_skip()
            .then(|| button(Deed::Skip, "Skip\u{2026}", Kind::Quiet).el());
        let icon = if left > 0 {
            rune::icon(&icons::TRIANGLE_ALERT, 16.0).color(c.warn)
        } else {
            rune::icon(&icons::CIRCLE_CHECK, 16.0).color(c.good)
        };
        let what = rune::row()
            .gap(8.0)
            .items_center()
            .child(icon)
            .child(line(doing.label(), style::LABEL, c.ink))
            .child(line(what, style::TEXT, c.quiet));
        let ways = rune::row()
            .gap(8.0)
            .child(
                button(Deed::Continue, "Continue", Kind::Main)
                    .off(left > 0)
                    .el(),
            )
            .children(skip)
            .child(button(Deed::Abort, "Stop\u{2026}", Kind::Quiet).el());
        // The files are next to it until there is a message to write.
        let below = if left > 0 { 6.0 } else { 0.0 };
        let ground = if left > 0 { c.warn } else { c.good };
        Some(card(look, ground, what, ways).pb(below))
    }

    /// What keeps every change from being made, and where it is. Not what Maia's own git has.
    pub(super) fn locked(&self, app: &App, id: Id) -> Option<El> {
        let lock = self.page.work()?.lock.as_ref()?;
        if app.git.changes.is_busy(self.repository.root()) {
            return None;
        }
        let look = &app.look;
        let c = &look.colors;
        let sign = rune::icon(&icons::TRIANGLE_ALERT, 16.0).color(c.warn);
        let what = rune::row()
            .gap(8.0)
            .child(sign)
            .child(words(lock.words(), style::TEXT, c.ink).min_w(0.0).grow(1.0));
        let path = lock.path().to_owned();
        let show = Button::new(look, format!("git/{id}/lock"), "Show in Folder")
            .on_press(move |app: &mut App, _: &mut Tx| app.show_file(&path))
            .el();
        Some(card(look, c.warn, what, rune::row().child(show)))
    }
}

/// `what` is to be known before anything else, and the `ways` on.
fn card(look: &Look, ground: Color, what: El, ways: El) -> El {
    let card = rune::col()
        .w_full()
        .padding(12.0)
        .gap(10.0)
        .radius(look.corner(style::CONTROL))
        .fill(ground.alpha(0.1))
        .child(what)
        .child(ways);
    rune::row().w_full().px(12.0).pt(12.0).child(card)
}

impl App {
    /// The message was changed: it is kept, so that it is still there when the page comes back.
    fn message_typed(&mut self, id: Id) {
        let Some(changes) = changes_mut(self, id) else {
            return;
        };
        let root = changes.repository.root().to_owned();
        let draft = changes.typed();
        self.git.keep_draft(root, draft);
    }
}
