//! What bringing a folder up to date with another would do, shown before it is done.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use maia_base::names::shown;
use maia_base::words::THE_BIN;
use maia_base::work::Cancel;
use maia_base::{say, the_bin};
use maia_ops::NoTrash;
use maia_ops::compare::{self, Plan};
use maia_ui::{
    Button, Dialog as Sheet, Kind, Look, badge, check, dot, icons, line, spinner, style, words,
};
use rune::{Color, Cx, El, ScrollSpec, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News};
use crate::files::common::{GONE_FOR_GOOD, name};

/// The height of a row of the list.
const ROW: f32 = 26.0;
/// Rows that are seen at once.
const SEEN: usize = 8;

/// What becomes of one thing there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    New,
    Newer,
    Differs,
    Unread,
    Trash,
}

/// The dialog.
struct Sync {
    from: PathBuf,
    to: PathBuf,
    plan: Option<Plan>,
    /// Where what it replaces is gone for good.
    no_trash: NoTrash,
    planning: Receiver<Option<(Plan, NoTrash)>>,
    cancel: Cancel,
    /// What only the other side has goes to the trash.
    mirror: bool,
}

impl Drop for Sync {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

pub fn open(app: &mut App, from: PathBuf, to: PathBuf) {
    if compare::one_inside_other(&from, &to) {
        return app.notices.say("One of these folders is inside the other");
    }
    let cancel = Cancel::new();
    let (here, there, stop) = (from.clone(), to.clone(), cancel.clone());
    let trash = app.engines.around.bin.clone();
    let planning = app.engines.long_errand(move || {
        let plan = compare::plan(&here, &there, &stop)?;
        let old = plan.update.iter().map(|(_, to)| to).chain(&plan.extra);
        let no_trash = NoTrash::of(&trash, old.map(PathBuf::as_path));
        Some((plan, no_trash))
    });
    app.show(Sync {
        from,
        to,
        plan: None,
        no_trash: NoTrash::default(),
        planning,
        cancel,
        mirror: false,
    });
}

impl Sync {
    /// How many rows the list has.
    fn count(&self) -> usize {
        self.plan.as_ref().map_or(0, |plan| {
            let extra = if self.mirror { plan.extra.len() } else { 0 };
            let stay = plan.differs.len() + plan.unreadable.len();
            plan.copy.len() + plan.update.len() + stay + extra
        })
    }

    /// What is in the row `at`, and what becomes of it.
    fn row_of(&self, at: usize) -> Option<(Change, &Path)> {
        let plan = self.plan.as_ref()?;
        let mut at = at;
        if let Some((_, to)) = plan.copy.get(at) {
            return Some((Change::New, to));
        }
        at -= plan.copy.len();
        if let Some((_, to)) = plan.update.get(at) {
            return Some((Change::Newer, to));
        }
        at -= plan.update.len();
        if let Some(path) = plan.differs.get(at) {
            return Some((Change::Differs, path));
        }
        at -= plan.differs.len();
        if let Some(path) = plan.unreadable.get(at) {
            return Some((Change::Unread, path));
        }
        at -= plan.unreadable.len();
        plan.extra
            .get(at)
            .map(|path| (Change::Trash, path.as_path()))
    }

    fn row(&self, look: &Look, at: usize) -> El {
        let c = &look.colors;
        let Some((change, path)) = self.row_of(at) else {
            return rune::el().h(ROW);
        };
        let (word, ink) = match change {
            Change::New => ("New", c.accent_text),
            Change::Newer => ("Newer", c.good),
            Change::Differs => ("Differs", c.warn),
            Change::Unread => ("Not read", c.warn),
            Change::Trash => (concat!("To ", the_bin!()), c.danger),
        };
        let short = path
            .strip_prefix(&self.to)
            .or_else(|_| path.strip_prefix(&self.from));
        let short = shown(short.unwrap_or(path));
        rune::row()
            .w_full()
            .h(ROW)
            .px(8.0)
            .gap(8.0)
            .items_center()
            .role("listitem")
            .label(format!("{word}: {short}"))
            .child(rune::row().w(64.0).child(badge(look, word, ink)))
            .child(
                line(short, style::TEXT, c.ink)
                    .truncate_middle()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
    }

    fn list(&self, look: &Look) -> El {
        let rows = rune::col()
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                self.count(),
                ROW,
                |_: &App, at| Cow::Owned(format!("sync/row/{at}")),
                |app: &App, at| {
                    let dialog = app.dialog_ref::<Self>();
                    dialog.map_or_else(|| rune::el().h(ROW), |it| it.row(&app.look, at))
                },
            );
        #[expect(clippy::cast_precision_loss, reason = "at most eight")]
        let high = self.count().min(SEEN) as f32 * ROW;
        rune::col()
            .key("sync/list")
            .w_full()
            .h(high + 8.0)
            .shrink()
            .min_h(2.0 * ROW)
            .py(4.0)
            .radius(look.corner(style::CONTROL))
            .fill(look.colors.desk)
            .role("list")
            .label(format!("What changes in {}", name(&self.to)))
            .scroll(ScrollSpec::default())
            .child(rows)
    }

    /// What it comes to, in a few lines.
    fn summary(&self, look: &Look, plan: &Plan) -> Vec<El> {
        let c = &look.colors;
        let row = |color: Color, text: String| {
            rune::row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(dot(color, 8.0))
                .child(words(text, style::TEXT, c.ink).shrink())
        };
        let mut rows = Vec::new();
        if !plan.copy.is_empty() {
            let items = say::count(plan.copy.len(), "new item is", "new items are");
            let size = say::size(plan.bytes);
            rows.push(row(
                c.accent,
                format!("{items} copied there. All copies take {size}"),
            ));
        }
        if !plan.update.is_empty() {
            let files = say::count(
                plan.update.len(),
                "newer file replaces the one there",
                "newer files replace the ones there",
            );
            rows.push(if self.no_trash.is_empty() {
                let go = if plan.update.len() == 1 { "goes" } else { "go" };
                row(c.good, format!("{files}, which {go} to {THE_BIN}"))
            } else {
                row(c.danger, format!("{files}. {GONE_FOR_GOOD}"))
            });
        }
        if !plan.differs.is_empty() {
            let files = say::count(
                plan.differs.len(),
                "file differs, but is not newer here, and is left as it is",
                "files differ, but are not newer here, and are left as they are",
            );
            rows.push(row(c.warn, files));
        }
        if !plan.unreadable.is_empty() {
            let folders = say::count(
                plan.unreadable.len(),
                "folder cannot be read and stays as it is",
                "folders cannot be read and stay as they are",
            );
            rows.push(row(c.warn, folders));
        }
        rows
    }

    /// The box to make it an exact copy.
    fn mirror_row(&self, look: &Look, plan: &Plan) -> Option<El> {
        // What can't go to the trash stays.
        if plan.extra.is_empty() || !self.no_trash.is_empty() {
            return None;
        }
        let items = say::count(plan.extra.len(), "item that is", "items that are");
        let label = format!("Also move {items} only there to {THE_BIN}");
        let ink = if self.mirror {
            look.colors.danger
        } else {
            look.colors.ink
        };
        let row = rune::row()
            .key("sync/mirror")
            .h(style::HIGH)
            .px(6.0)
            .ml(-6.0)
            .gap(8.0)
            .items_center()
            .radius(look.corner(style::CONTROL))
            .role("checkbox")
            .label(label.clone())
            .checked(self.mirror)
            .child(check(look, self.mirror, false))
            .child(line(label, style::TEXT, ink).truncate().shrink());
        Some(
            look.answers(row, None)
                .on_press(|app: &mut App, _: &mut Tx| {
                    if let Some(it) = app.dialog_as::<Self>() {
                        it.mirror = !it.mirror;
                    }
                }),
        )
    }

    fn start(&self, app: &mut App) -> News {
        let task = self.plan.as_ref().and_then(|plan| plan.task(self.mirror));
        let Some(task) = task else { return News::Some };
        let done = format!("“{}” is up to date", name(&self.to));
        app.start_told(task, Some(done), self.no_trash.clone());
        News::Close
    }
}

impl Dialog for Sync {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let mut body = Vec::new();
        let is_same = self.plan.as_ref().is_some_and(|plan| {
            plan.copy.is_empty()
                && plan.update.is_empty()
                && plan.extra.is_empty()
                && plan.differs.is_empty()
                && plan.unreadable.is_empty()
        });
        match &self.plan {
            None => body.push(
                rune::row()
                    .w_full()
                    .h(96.0)
                    .gap(10.0)
                    .center()
                    .child(spinner(look, 16.0, c.faint))
                    .child(line("Comparing the folders", style::TEXT, c.quiet)),
            ),
            Some(_) if is_same => {
                body.push(words("Everything is there already.", style::TEXT, c.ink));
            }
            Some(plan) => {
                body.extend(self.summary(look, plan));
                body.extend(self.mirror_row(look, plan));
                if self.count() > 0 {
                    body.push(self.list(look));
                }
            }
        }
        let can = self
            .plan
            .as_ref()
            .is_some_and(|it| it.task(self.mirror).is_some());
        let no = Button::new(look, "sync/no", if is_same { "Close" } else { "Cancel" })
            .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
            .el();
        let yes = (!is_same).then(|| {
            Button::new(look, "sync/yes", "Sync")
                .kind(if self.mirror {
                    Kind::Danger
                } else {
                    Kind::Main
                })
                .off(!can)
                .on_press(|app: &mut App, _: &mut Tx| {
                    app.in_dialog(|it: &mut Self, app| it.start(app));
                })
                .el()
        });
        Sheet::new(look, "sync", format!("Sync into “{}”", name(&self.to)))
            .icon(&icons::FOLDER_SYNC)
            .about(format!(
                "What is only in {}, or newer there, is copied. That folder stays as it is.",
                app.short(&self.from)
            ))
            .width(560.0)
            .body(body)
            .foot(std::iter::once(no).chain(yes))
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if self.plan.is_some() {
            return News::None;
        }
        match self.planning.try_recv() {
            Ok(Some((plan, no_trash))) => {
                let key = if plan.task(false).is_some() {
                    "sync/yes"
                } else {
                    "sync/no"
                };
                tx.focus_when_shown(key, false);
                (self.plan, self.no_trash) = (Some(plan), no_trash);
                tx.instant();
                News::Some
            }
            _ => News::None,
        }
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.plan.is_none()
    }
}
