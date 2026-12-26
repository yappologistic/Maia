//! Many names changed at once, by rules or by typing into all of them together. Every new name is
//! shown beside the old one before anything is renamed.

mod rules;
#[cfg(test)]
mod tests;
mod together;

use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use maia_base::say;
use maia_base::work::Cancel;
use maia_ops::Task;
use maia_ops::music::{self, Tags};
use maia_ops::rename::{Batch, Field, Fields, Problem, Rules};
use maia_ui::{Button, Dialog as Sheet, Kind, Look, Segments, icons, line, style, words};
use rune::{Cx, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx};

use crate::app::App;
use crate::dialog::{Dialog, News};

/// From this width of the window on, what is found and what replaces it stand in one row.
const ROOMY: f32 = 600.0;
const KEY: &str = "naming";
/// The height of a row with an old and a new name.
const ROW: f32 = 28.0;
/// Rows that are seen at once.
const SEEN: usize = 9;

/// How the names are changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Rules,
    Together,
}

/// The dialog.
pub struct Naming {
    way: Way,
    batch: Batch,
    fields: Fields,
    /// What is typed: the pattern, the first number, what is found and what stands for it.
    typed: Typed,
    /// Names in the folders that are listed, so that a key asks no disk.
    listed: HashSet<PathBuf>,
    /// The folder those are of.
    folder: PathBuf,
    status: Status,
    /// The list of ways to write letters is open, where the window has no room for all.
    cases: bool,
    tags: Option<Receiver<Vec<Option<Tags>>>>,
    cancel: Cancel,
}

/// How things stand, below the names.
#[derive(Debug, Default)]
struct Status {
    words: String,
    wrong: bool,
    /// There are names to change, and all of them can be.
    ready: bool,
}

#[derive(Debug, Default)]
struct Typed {
    name: TextEdit,
    start: TextEdit,
    find: TextEdit,
    replace: TextEdit,
    rules: Rules,
}

impl Drop for Naming {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Whether something has the name `path` already.
fn is_taken(listed: &HashSet<PathBuf>, folder: &Path, path: &Path) -> bool {
    if path.parent() == Some(folder) {
        return listed.contains(path);
    }
    path.symlink_metadata().is_ok()
}

impl Naming {
    fn new(items: Vec<(PathBuf, bool)>, way: Way, app: &App) -> Self {
        let tab = app.tab();
        let folder = tab.path.clone();
        let mut listed = HashSet::new();
        tab.listing.each(0..tab.listing.end(), |_, item| {
            listed.insert(item.path(tab.listing.root()));
        });
        let mut naming = Self {
            way,
            batch: Batch::new(items.iter().cloned()),
            fields: Fields::new(items),
            typed: Typed::default(),
            listed,
            folder,
            status: Status::default(),
            cases: false,
            tags: None,
            cancel: Cancel::new(),
        };
        naming.settle();
        naming
    }

    fn count(&self) -> usize {
        self.batch.rows().len()
    }

    /// Makes the names again by the rules as they are typed now.
    fn make(&mut self, app: &App) {
        let typed = &mut self.typed;
        typed.rules.name.clone_from(&typed.name.text);
        typed.rules.start.clone_from(&typed.start.text);
        typed.rules.find.clone_from(&typed.find.text);
        typed.rules.replace.clone_from(&typed.replace.text);
        let (listed, folder) = (&self.listed, &self.folder);
        let taken = |path: &Path| is_taken(listed, folder, path);
        self.batch.set_rules(typed.rules.clone(), &taken);
        if self.batch.wants_tags() && self.tags.is_none() {
            let rows = self.batch.rows().iter();
            let paths: Vec<PathBuf> = rows.map(|row| row.path.clone()).collect();
            let (tools, cancel) = (app.engines.around.tools.clone(), self.cancel.clone());
            let read = move || music::read_for_names(&paths, &tools, &cancel);
            self.tags = Some(app.engines.errand(read));
        }
        self.settle();
    }

    /// Works out how things stand after a change.
    fn settle(&mut self) {
        let (listed, folder) = (&self.listed, &self.folder);
        let taken = |path: &Path| is_taken(listed, folder, path);
        let (words, wrong) = match self.way {
            Way::Rules => self.batch.status(),
            Way::Together => match self.fields.reason(&taken) {
                Some(why) => (why, true),
                None => match self.fields.plan().len() {
                    0 => ("Nothing changes yet".into(), false),
                    some => (format!("{} to rename", say::number(some as u64)), false),
                },
            },
        };
        self.status = Status {
            words,
            wrong,
            ready: !wrong && !self.plan().is_empty(),
        };
    }

    /// The new names.
    fn plan(&self) -> Vec<(PathBuf, OsString)> {
        match self.way {
            Way::Rules => self.batch.plan(),
            Way::Together => self.fields.plan(),
        }
    }

    fn list(&self, look: &Look) -> El {
        let rows = rune::col()
            .w_full()
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                self.count(),
                ROW,
                |_: &App, at| Cow::Owned(format!("{KEY}/row/{at}")),
                |app: &App, at| {
                    let dialog = app.dialog_ref::<Self>();
                    dialog.map_or_else(|| rune::el().h(ROW), |it| it.row(&app.look, at))
                },
            );
        #[expect(clippy::cast_precision_loss, reason = "at most nine")]
        let high = self.count().min(SEEN) as f32 * ROW;
        let list = rune::col()
            .key(format!("{KEY}/list"))
            .w_full()
            .h(high + 8.0)
            .shrink()
            .min_h(3.0 * ROW)
            .py(4.0)
            .radius(look.corner(style::CONTROL))
            .fill(look.colors.desk)
            .scroll(ScrollSpec::default())
            .child(rows);
        match self.way {
            Way::Rules => list.role("list").label("The new names"),
            Way::Together => list
                .role("textbox")
                .label("All names, typed into together")
                .focusable(true)
                .focus_ring(2.0, 0.0, look.colors.accent)
                .autofocus(),
        }
    }

    fn row(&self, look: &Look, at: usize) -> El {
        let c = &look.colors;
        let Some(row) = self.batch.rows().get(at) else {
            return rune::el().h(ROW);
        };
        let old = row.path.file_name().unwrap_or_default().to_string_lossy();
        let (new, problem) = match self.way {
            Way::Rules => (self.made(look, at), row.problem),
            Way::Together => {
                let field = self.fields.all().get(at);
                let new = field.map_or_else(rune::el, |field| together::typed(look, field));
                let problem = self.problem_of(at);
                (new, problem)
            }
        };
        let half = |el: El| {
            rune::row()
                .flex_basis(0.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .clip_x()
                .child(el)
        };
        let why = problem.map(|it| line(it.short(), style::META, c.danger));
        rune::row()
            .w_full()
            .h(ROW)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .role("listitem")
            .label(self.said(at, &old, problem))
            .child(half(
                line(old.into_owned(), style::TEXT, c.quiet)
                    .truncate()
                    .shrink(),
            ))
            .child(rune::icon(&icons::ARROW_RIGHT, 14.0).color(c.faint))
            .child(half(new))
            .children(why)
    }

    /// What somebody who cannot see the row hears.
    fn said(&self, at: usize, old: &str, problem: Option<Problem>) -> String {
        let new = match self.way {
            Way::Rules => {
                let row = self.batch.rows().get(at);
                row.map(|row| row.name.to_string_lossy().into_owned())
            }
            Way::Together => self.fields.all().get(at).map(Field::text),
        };
        let new = new.unwrap_or_default();
        let why = problem.map(|it| format!(", {}", it.short()));
        format!("{old} becomes {new}{}", why.unwrap_or_default())
    }

    fn problem_of(&self, at: usize) -> Option<Problem> {
        self.fields.found_problems().get(at).copied().flatten()
    }
}

impl Dialog for Naming {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let ways = Segments::new(
            look,
            "naming/way",
            "How the names are changed",
            ["By Rules", "Type in All"],
            usize::from(self.way == Way::Together),
        )
        .el(|app: &mut App, at, tx: &mut Tx| {
            let way = if at == 0 { Way::Rules } else { Way::Together };
            app.change_names_by(way, tx);
        });
        let above = match self.way {
            Way::Rules => self.rules_view(app, cx.window_size().0 >= ROOMY),
            Way::Together => together::tools(look),
        };
        let ink = if self.status.wrong { c.danger } else { c.quiet };
        let status = words(self.status.words.clone(), style::TEXT, ink)
            .role("status")
            .grow(1.0)
            .shrink()
            .min_w(0.0);
        let title = format!("Rename {}", say::count(self.count(), "item", "items"));
        Sheet::new(look, KEY, title)
            .icon(&icons::PEN_LINE)
            .width(680.0)
            .head([ways])
            .body([above, self.list(look)])
            .foot([
                status,
                Button::new(look, "naming/no", "Cancel")
                    .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                    .el(),
                Button::new(look, "naming/yes", "Rename")
                    .kind(Kind::Main)
                    .off(!self.status.ready)
                    .on_press(|app: &mut App, _: &mut Tx| app.rename_all())
                    .el(),
            ])
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let on_button = !tx.text_focused() && !together::has_keys(tx) && tx.focused().is_some();
        if event.key == Key::Enter && !on_button {
            return self.apply(app);
        }
        if self.way == Way::Together && together::has_keys(tx) {
            return self.typed_key(event, tx);
        }
        News::None
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        let Some(Ok(tags)) = self.tags.as_ref().map(Receiver::try_recv) else {
            return News::None;
        };
        self.tags = None;
        let (listed, folder) = (&self.listed, &self.folder);
        let taken = |path: &Path| is_taken(listed, folder, path);
        self.batch.set_tags(tags, &taken);
        self.settle();
        News::Some
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        self.tags.is_some()
    }
}

impl Naming {
    fn apply(&mut self, app: &mut App) -> News {
        if !self.status.ready {
            return News::Some;
        }
        let plan = self.plan();
        let new: Vec<PathBuf> = plan
            .iter()
            .map(|(path, name)| path.with_file_name(name))
            .collect();
        if !app.rename_in_archive(&plan) {
            let done = format!("Renamed {}", say::count(plan.len(), "item", "items"));
            app.start(Task::Rename(plan), Some(done));
        }
        app.tab_mut().choose_when_read(&new);
        News::Close
    }
}

impl App {
    /// Lets the names of what is chosen be made by rules.
    pub(super) fn rename_by_rules(&mut self, tx: &mut Tx) {
        self.rename_many(Way::Rules, tx);
    }

    /// Lets the names of what is chosen be changed together, by typing.
    pub fn rename_together(&mut self, tx: &mut Tx) {
        self.rename_many(Way::Together, tx);
    }

    fn rename_many(&mut self, way: Way, tx: &mut Tx) {
        let tab = self.tab();
        let view = Arc::clone(&tab.view);
        let chosen = tab.choice.targets(&view);
        let item = |id: u32| Some((tab.path_of(id)?, tab.item(id)?.is_folder()));
        let items: Vec<(PathBuf, bool)> = chosen.into_iter().filter_map(item).collect();
        if items.is_empty() {
            return self.notices.say("Choose what to rename first");
        }
        if tab.archive.is_none() && !tab.is_real() {
            return self.notices.say("Open the folder of these to rename them");
        }
        let naming = Naming::new(items, way, self);
        self.show(naming);
        if way == Way::Rules {
            tx.focus_when_shown(rules::NAME, false);
        }
    }

    fn change_names_by(&mut self, way: Way, tx: &mut Tx) {
        if let Some(it) = self.dialog_as::<Naming>() {
            it.way = way;
            it.settle();
            let key = match way {
                Way::Rules => rules::NAME.to_owned(),
                Way::Together => format!("{KEY}/list"),
            };
            tx.focus_when_shown(key, false);
        }
    }

    fn rename_all(&mut self) {
        self.in_dialog(|it: &mut Naming, app| it.apply(app));
    }
}

/// The dialog with these rules, for pictures.
#[cfg(any(test, feature = "pictures"))]
pub fn ruled(app: &mut App, name: &str, find: &str, replace: &str) {
    app.in_dialog(|it: &mut Naming, app| {
        it.typed.name = TextEdit::new(name);
        it.typed.find = TextEdit::new(find);
        it.typed.replace = TextEdit::new(replace);
        it.make(app);
        News::Some
    });
}
