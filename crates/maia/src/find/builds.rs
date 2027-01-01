//! Clean Build Folders: what builds and installs left below a folder and make again, to be moved
//! to the trash or deleted.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_base::meant::Meant;
use maia_base::names::shown;
use maia_base::words::{BIN, THE_BIN};
use maia_base::{bin, the_bin};
use maia_base::{say, time};
use maia_find::builds::{Found, News as Heard, Scan, is_still};
use maia_ops::Task;
use maia_ui::{Button, Dialog as Sheet, Inks, Kind, check_in_line, icons, line, spinner, style};
use rune::{Cx, El, Key, KeyEvent, Tx};

use super::ask::{self, Ask, Return};
use super::rows::{self, TWO, nothing, row, rows_alone, status, step, two};
use crate::app::App;
use crate::dialog::{Dialog, News};

/// The key of the sheet, which those of its buttons begin with.
const KEY: &str = "builds";
const LIST: &str = "builds/list";
/// Untouched for this long, a build is probably not one of now.
const OLD: i64 = 30 * 86_400;

/// The folders that are what they were, and how many are not.
type Sure = (Vec<Meant>, usize);

pub(super) struct Builds {
    root: PathBuf,
    scan: Scan,
    done: bool,
    found: Vec<Found>,
    checked: HashSet<PathBuf>,
    at: usize,
    /// Whether the person moved it.
    moved: bool,
    ask: Option<(Ask, bool)>,
    /// The folders that still are what they were, and how many are not, asked just before they go.
    sure: Option<(Receiver<Sure>, bool)>,
}

pub(super) fn open(app: &mut App, root: PathBuf) {
    let scan = Scan::start(root.clone(), app.engines.bell.wake());
    app.show(Builds {
        root,
        scan,
        done: false,
        found: Vec::new(),
        checked: HashSet::new(),
        at: 0,
        moved: false,
        ask: None,
        sure: None,
    });
}

impl Builds {
    fn chosen(&self) -> impl Iterator<Item = &Found> {
        self.found
            .iter()
            .filter(|found| self.checked.contains(&found.path))
    }

    /// Bytes in the checked folders, once each was added up.
    fn size(&self) -> Option<u64> {
        self.chosen().map(|found| found.size).sum()
    }

    fn toggle(&mut self, at: usize) -> News {
        self.moved = true;
        self.at = at;
        if let Some(found) = self.found.get(at)
            && !self.checked.remove(&found.path)
        {
            self.checked.insert(found.path.clone());
        }
        self.ask = None;
        News::Some
    }

    fn old(&self) -> HashSet<PathBuf> {
        let now = time::now();
        let old = |found: &&Found| found.modified.is_some_and(|at| now - at >= OLD);
        let old = self.found.iter().filter(old);
        old.map(|found| found.path.clone()).collect()
    }

    /// Checks `these`; when they are checked already and nothing else, none.
    fn check(&mut self, these: HashSet<PathBuf>) -> News {
        self.checked = if self.checked == these {
            HashSet::new()
        } else {
            these
        };
        self.ask = None;
        News::Some
    }

    /// Asks before the checked folders go. Only once their sizes are known: the question says
    /// what is lost.
    fn ask(&mut self, for_good: bool, tx: &mut Tx) -> News {
        let news = self.ask_at(for_good, tx.clock());
        if let Some((ask, _)) = &self.ask {
            ask.comes_up(KEY, tx);
        }
        news
    }

    fn ask_at(&mut self, for_good: bool, now: f64) -> News {
        let count = self.checked.len();
        let Some(size) = self.size().filter(|_| count > 0 && self.sure.is_none()) else {
            return News::None;
        };
        let what = format!("{} ({})", folders(count), say::size(size));
        self.ask = Some((
            if for_good {
                Ask {
                    words: format!("Delete {what} for good?"),
                    about: "This can't be undone. A build or an install makes them again.".into(),
                    yes: "Delete",
                    for_good,
                    is_red: false,
                    since: now,
                }
            } else {
                Ask {
                    words: format!("Move {what} to {THE_BIN}?"),
                    about: "A build or an install makes them again.".into(),
                    yes: concat!("Move to ", bin!()),
                    for_good,
                    is_red: false,
                    since: now,
                }
            },
            for_good,
        ));
        News::Some
    }

    /// The person said yes: each folder is looked at once more before anything goes.
    fn go(&mut self, app: &App) -> News {
        let Some((_, for_good)) = self.ask.take() else {
            return News::None;
        };
        let chosen: Vec<_> = self
            .chosen()
            .map(|found| (found.path.clone(), found.build))
            .collect();
        let sure = app.engines.long_errand(move || {
            let all = chosen.len();
            let still = chosen
                .into_iter()
                .filter(|(path, build)| is_still(path, *build));
            let still = Meant::all(still.map(|(path, _)| path));
            let other = all - still.len();
            (still, other)
        });
        self.sure = Some((sure, for_good));
        News::Some
    }

    fn told(&self) -> String {
        let count = self.found.len();
        if !self.done {
            return match count {
                0 => "Looking…".into(),
                _ => format!("Looking… {} so far", folders(count)),
            };
        }
        if count == 0 {
            return "No build folders here".into();
        }
        match self
            .found
            .iter()
            .map(|found| found.size)
            .sum::<Option<u64>>()
        {
            Some(size) => format!("{}, {}", folders(count), say::size(size)),
            None => format!("{}, adding them up…", folders(count)),
        }
    }

    fn take_in(&mut self, heard: Vec<Heard>) {
        for news in heard {
            match news {
                Heard::Found(found) => self.found.push(found),
                Heard::Size(path, size) => {
                    let known = self.found.iter_mut().find(|found| found.path == path);
                    if let Some(found) = known {
                        found.size = Some(size);
                    }
                }
            }
        }
    }

    /// All is found and added up: the largest come first.
    fn end(&mut self) {
        self.done = true;
        // One that nobody moved stays at the first, whichever that is.
        let here = self.found.get(self.at).filter(|_| self.moved);
        let here = here.map(|found| found.path.clone());
        self.found.sort_by(|a, b| {
            let size = b.size.cmp(&a.size);
            size.then_with(|| a.path.cmp(&b.path))
        });
        let place = |path| self.found.iter().position(|found| found.path == path);
        self.at = here.and_then(place).unwrap_or(0);
    }

    fn foot(&self, app: &App, narrow: bool) -> Vec<El> {
        let look = &app.look;
        if let Some((ask, _)) = &self.ask {
            return ask::foot(
                look,
                KEY,
                ask,
                narrow,
                rows::on_and_back(LIST, |it: &mut Self, app, _| it.go(app)),
                rows::on_and_back(LIST, |it: &mut Self, _, _| {
                    it.ask = None;
                    News::Some
                }),
            );
        }
        if self.sure.is_some() {
            let ring = spinner(look, 14.0, look.colors.quiet);
            return vec![ring, status(look, "Checking once more…")];
        }
        let size = self.size();
        let some = !self.checked.is_empty();
        let label = match size.filter(|_| some) {
            Some(size) => format!("Move {} to {BIN}", say::size(size)),
            None => concat!("Move to ", bin!()).to_owned(),
        };
        vec![
            status(look, self.told()),
            Button::new(look, "builds/delete", "Delete")
                .off(!some || size.is_none())
                .help(
                    concat!("For good, not to ", the_bin!()),
                    vec!["Shift".into(), "Del".into()],
                )
                .on_press(rows::on_and_back(LIST, |it: &mut Self, _, tx| {
                    it.ask(true, tx)
                }))
                .el(),
            Button::new(look, "builds/trash", label)
                .kind(Kind::Main)
                .off(!some || size.is_none())
                .on_press(rows::on_and_back(LIST, |it: &mut Self, _, tx| {
                    it.ask(false, tx)
                }))
                .el(),
        ]
    }
}

/// "1 folder", "12 folders".
fn folders(count: usize) -> String {
    say::count(count, "folder", "folders")
}

impl Dialog for Builds {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let count = self.found.len();
        let list = if count > 0 {
            rows_alone(app, LIST, count, self.at, |_, _| TWO, one)
        } else if self.done {
            rows::nothing_alone(LIST, nothing(look, "No build folders here"))
        } else {
            rows::nothing_alone(LIST, nothing(look, "Looking…"))
        };
        let old = self.old().len();
        let old = (old > 0).then(|| {
            Button::new(
                look,
                "builds/old",
                format!(
                    "Check the {} untouched for a month",
                    say::number(old as u64)
                ),
            )
            .help("", vec!["Ctrl".into(), "M".into()])
            .on_press(rows::on(|it: &mut Self, _, _| {
                let old = it.old();
                it.check(old)
            }))
            .el()
        });
        let all = (count > 0).then(|| {
            Button::new(look, "builds/all", "Check All")
                .help("", vec!["Ctrl".into(), "A".into()])
                .on_press(rows::on(|it: &mut Self, _, _| it.all()))
                .el()
        });
        let bar = (count > 0).then(|| {
            rune::row()
                .w_full()
                .flex_wrap()
                .px(18.0)
                .pb(10.0)
                .gap(8.0)
                .children(all)
                .children(old)
        });
        Sheet::new(look, KEY, "Clean build folders")
            .about(format!(
                "What builds and installs left in {}. They make it again.",
                app.place_words(&self.root, "your home folder")
            ))
            .icon(&icons::BRUSH_CLEANING)
            .width(720.0)
            .flush()
            .body(bar.into_iter().chain([maia_ui::hairline(look), list]))
            .foot(self.foot(app, rows::wide(cx) < rows::NARROW))
            .el(rows::on(|it: &mut Self, _, _| ask::close(&mut it.ask)))
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if self.sure.is_some() {
            return News::None;
        }
        if event.key == Key::Escape && self.ask.take().is_some() {
            tx.focus(LIST, false);
            return News::Some;
        }
        if step(&mut self.at, self.found.len(), event, true) {
            self.moved = true;
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if event.is_command('a') {
            return self.all();
        }
        if event.is_command('m') {
            let old = self.old();
            return self.check(old);
        }
        if event.key == Key::Delete && rows::is_free(tx) {
            return self.ask(event.mods.shift, tx);
        }
        if rows::is_space(event, tx) {
            return self.toggle(self.at);
        }
        if rows::is_return(event, tx) {
            return match &self.ask {
                Some((ask, _)) => match ask.on_return(tx) {
                    Return::Unread => News::Some,
                    Return::Yes => self.go(app),
                    Return::No => ask::close(&mut self.ask),
                },
                None => self.ask(false, tx),
            };
        }
        News::None
    }

    /// The question before folders go says how much that is, which may still be added up.
    fn waits(&self, event: &KeyEvent, tx: &Tx) -> bool {
        let asks = rows::is_return(event, tx) || event.key == Key::Delete && rows::is_free(tx);
        asks && self.size().is_none()
    }

    #[cfg(test)]
    fn is_busy(&self) -> bool {
        !self.done || self.sure.is_some()
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        if let Some((sure, for_good)) = &self.sure {
            let Ok((still, other)) = sure.try_recv() else {
                return News::None;
            };
            app.clear_builds(still, other, *for_good);
            return News::Close;
        }
        let heard = self.scan.news().unwrap_or_default();
        let ends = self.scan.is_done() && !self.done;
        if heard.is_empty() && !ends {
            return News::None;
        }
        if self.found.is_empty() {
            rows::take_keyboard(tx, LIST);
        }
        self.take_in(heard);
        if ends {
            self.end();
            rows::reveal(tx, LIST, self.at);
        }
        tx.instant();
        News::Some
    }
}

impl Builds {
    fn all(&mut self) -> News {
        self.check(self.found.iter().map(|found| found.path.clone()).collect())
    }
}

#[cfg(any(test, feature = "pictures"))]
impl Builds {
    /// Waits until all is found and checks the old ones; `asks` whether they should go.
    pub(super) fn ready(app: &mut App, asks: bool) {
        let Some(it) = app.dialog_as::<Self>() else {
            return;
        };
        super::scenes::until(|| {
            let heard = it.scan.news().unwrap_or_default();
            it.take_in(heard);
            it.scan.is_done()
        });
        it.end();
        it.toggle(0);
        if asks {
            it.toggle(1);
            it.ask_at(false, 0.0);
        }
    }
}

impl App {
    fn clear_builds(&mut self, still: Vec<Meant>, other: usize, for_good: bool) {
        if other > 0 {
            let folders = folders(other);
            self.notices.complain(format!(
                "Left {folders} alone: not the same as when they were listed"
            ));
        }
        if still.is_empty() {
            return;
        }
        let what = folders(still.len());
        if for_good {
            self.start(Task::Delete(still), Some(format!("Deleted {what}")));
        } else {
            let done = format!("Moved {what} to {THE_BIN}");
            let still = still.iter().map(|it| it.path().to_owned()).collect();
            self.start(Task::Trash(still), Some(done));
        }
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(it) = app.dialog_ref::<Builds>() else {
        return rune::el();
    };
    let Some(found) = it.found.get(at) else {
        return rune::el();
    };
    let look = &app.look;
    let here = at == it.at;
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    let on = it.checked.contains(&found.path);
    let below = found.path.strip_prefix(&it.root).unwrap_or(&found.path);
    let below = shown(below);
    let mut about = found.build.title().to_owned();
    if let Some(at) = found.modified {
        about.push_str(" · changed ");
        about.push_str(&time::ago(at, time::now()));
    }
    let size = match found.size {
        Some(size) => rune::text(say::size(size))
            .font(style::META)
            .color(ink)
            .nowrap(),
        None => spinner(look, 12.0, faint),
    };
    row(look, TWO, here)
        .role("checkbox")
        .checked(on)
        .child(check_in_line(look, on, false))
        .child(two(
            line(below, style::TEXT, ink).truncate_middle(),
            line(about, style::META, faint).truncate(),
        ))
        .child(size)
        .on_press(rows::on(move |it: &mut Builds, _, _| it.toggle(at)))
}

#[cfg(test)]
mod tests {
    use maia_find::builds::Build;

    use super::*;
    use crate::tests::Stage;

    #[test]
    fn a_key_that_asks_waits_until_it_is_known_how_much_goes() {
        for (key, asks) in [
            ("enter", "Move 1 folder (9.0 KB)"),
            ("delete", "Move 1 folder (9.0 KB)"),
            ("shift delete", "Delete 1 folder (9.0 KB) for good?"),
        ] {
            let mut stage = Stage::new(&["empty/"]);
            let (path, empty) = (stage.path("one/target"), stage.path("empty"));
            open(stage.app(), empty);
            stage.rest();
            stage
                .app()
                .dialog_as::<Builds>()
                .unwrap()
                .found
                .push(Found {
                    path: path.clone(),
                    build: Build::Rust,
                    modified: None,
                    size: None,
                });
            stage.press("space");
            stage.press(key);
            assert!(!stage.shows(asks), "{key}: too early");
            let it = stage.app().dialog_as::<Builds>().unwrap();
            it.take_in(vec![Heard::Size(path, 9_000)]);
            stage.sees(asks);
        }
    }
}
