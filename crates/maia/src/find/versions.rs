//! Previous Versions: what the snapshots of the disk still have of a file, to look at and to
//! bring back.

mod preview;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_base::{mounts, say, the_bin, time};
use maia_find::versions::{Version, Versions, copy_name};
use maia_ops::Task;
use maia_ui::{Button, Dialog as Sheet, Inks, Kind, hairline, icons, line, style, words};
use rune::{Cx, El, KeyEvent, Tx};

use super::name_of;
use super::rows::{self, TWO, nothing, row, rows_alone, status, step};
use crate::app::App;
use crate::dialog::{Dialog, News};
use preview::Preview;

const LIST: &str = "versions/list";
/// Below this width the preview goes under the list.
const NARROW: f32 = 720.0;

pub(super) struct Earlier {
    file: PathBuf,
    search: Versions,
    at: usize,
    preview: Option<Preview>,
    loading: Option<Receiver<Preview>>,
}

pub(super) fn open(app: &mut App) {
    let Some(file) = app.file_meant() else {
        return;
    };
    let wake = app.engines.bell.wake();
    show(app, Versions::start(file.clone(), mounts::all, wake), file);
}

/// Shows what `search` finds of `file`.
pub fn show(app: &mut App, search: Versions, file: PathBuf) {
    app.show(Earlier {
        file,
        search,
        at: 0,
        preview: None,
        loading: None,
    });
}

impl Earlier {
    fn versions(&self) -> &[Version] {
        self.search
            .found()
            .map(|found| found.versions.as_slice())
            .unwrap_or_default()
    }

    /// Reads the version the keyboard is at.
    fn look(&mut self, app: &App) {
        let Some(version) = self.versions().get(self.at) else {
            return;
        };
        let path = version.path.clone();
        // The one before stays until this one is there.
        self.loading = Some(app.engines.errand(move || Preview::of(&path)));
    }

    fn choose(&mut self, app: &App, at: usize) -> News {
        self.at = at;
        self.look(app);
        News::Some
    }

    /// Puts the version where the file is, or beside it.
    fn restore(&self, app: &mut App, beside: bool) -> News {
        let Some(version) = self.versions().get(self.at) else {
            return News::None;
        };
        let name = name_of(&self.file);
        let day = day(app, version);
        let (to, done) = if beside {
            let wanted = self
                .file
                .with_file_name(copy_name(&self.file, version.taken));
            let to = free(wanted);
            let done = format!("Saved the version from {day} as {}", name_of(&to));
            (to, done)
        } else {
            let done = format!("Restored {name} from {day}");
            (self.file.clone(), done)
        };
        let version = version.path.clone();
        app.start(Task::PutBack { version, to }, Some(done));
        News::Close
    }
}

/// `wanted`, or the first name like it that nothing has: "a (2).txt".
fn free(wanted: PathBuf) -> PathBuf {
    let taken = |path: &PathBuf| path.symlink_metadata().is_ok();
    if !taken(&wanted) {
        return wanted;
    }
    let stem = wanted.file_stem().unwrap_or_default().to_os_string();
    let numbered = (2_u32..).map(|number| {
        let mut name = stem.clone();
        name.push(format!(" ({number})"));
        if let Some(end) = wanted.extension() {
            name.push(".");
            name.push(end);
        }
        wanted.with_file_name(name)
    });
    numbered
        .into_iter()
        .find(|path| !taken(path))
        .unwrap_or(wanted)
}

/// When a version is from, as the person writes dates.
fn day(app: &App, version: &Version) -> String {
    time::date(moment(version), &app.settings.date_format)
}

fn moment(version: &Version) -> i64 {
    version.taken.unwrap_or(version.modified)
}

impl Dialog for Earlier {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let count = self.versions().len();
        let narrow = rows::wide(cx) < NARROW;
        let found = self.search.found();
        let body = match found {
            None => rows::nothing_alone(LIST, nothing(look, "Looking in the snapshots…")),
            Some(found) if count == 0 => {
                let note = words(found.empty_note(), style::TEXT, c.quiet)
                    .max_w(440.0)
                    .align(rune::Align::Center);
                let note = rune::row().w_full().py(40.0).px(24.0).center().child(note);
                rows::nothing_alone(LIST, note)
            }
            Some(_) => {
                let list = rows_alone(app, LIST, count, self.at, |_, _| TWO, one);
                let shown = self.preview.as_ref().map(|preview| preview.view(app));
                let shown = rune::col()
                    .key("versions/preview")
                    .role("region")
                    .label("The version that is chosen")
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .min_h(0.0)
                    .children(shown);
                if narrow {
                    let high = rows::high(count.min(3), TWO);
                    rune::col()
                        .w_full()
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .child(rune::col().w_full().h(high).child(list))
                        .child(hairline(look))
                        .child(shown.w_full())
                } else {
                    rune::row()
                        .w_full()
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .items_stretch()
                        .child(rune::col().w(300.0).min_h(0.0).child(list))
                        .child(rune::el().w(1.0).fill(c.line))
                        .child(shown)
                }
            }
        };
        let locked = found
            .filter(|_| count > 0)
            .and_then(maia_find::versions::Found::locked_note);
        let mut sheet = Sheet::new(
            look,
            "versions",
            format!("Earlier versions of “{}”", name_of(&self.file)),
        )
        .icon(&icons::HISTORY)
        .width(900.0)
        .flush()
        .body([hairline(look), body]);
        if count > 0 {
            sheet = sheet.height(620.0).foot([
                status(look, locked.unwrap_or_default()),
                Button::new(look, "versions/copy", "Restore as Copy")
                    .help("Puts this version beside the file", Vec::new())
                    .on_press(rows::on(|it: &mut Self, app, _| it.restore(app, true)))
                    .el(),
                Button::new(look, "versions/restore", "Restore")
                    .kind(Kind::Main)
                    .help(
                        concat!(
                            "Puts this version in place of the file, which goes to ",
                            the_bin!()
                        ),
                        Vec::new(),
                    )
                    .on_press(rows::on(|it: &mut Self, app, _| it.restore(app, false)))
                    .el(),
            ]);
        }
        sheet.el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        let count = self.versions().len();
        if step(&mut self.at, count, event, true) {
            rows::reveal(tx, LIST, self.at);
            self.look(app);
            return News::Some;
        }
        News::None
    }

    fn poll(&mut self, app: &mut App, tx: &mut Tx) -> News {
        let mut changed = self.search.poll();
        if changed {
            rows::take_keyboard(tx, LIST);
            self.look(app);
        }
        if let Some(loading) = &self.loading
            && let Ok(preview) = loading.try_recv()
        {
            (self.preview, self.loading) = (Some(preview), None);
            changed = true;
        }
        if !changed {
            return News::None;
        }
        tx.instant();
        News::Some
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(it) = app.dialog_ref::<Earlier>() else {
        return rune::el();
    };
    let Some(version) = it.versions().get(at) else {
        return rune::el();
    };
    let look = &app.look;
    let here = at == it.at;
    let Inks {
        name: ink,
        more: faint,
        ..
    } = look.colors.inks(here);
    let day = day(app, version);
    let kept = if version.label.is_empty() {
        version.keeper.name()
    } else {
        &version.label
    };
    // Some snapshots are an hour apart: the time tells them apart.
    let about = format!("{} · {kept}", time::format(moment(version), "%H:%M"));
    row(look, TWO, here)
        .child(
            rune::col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(line(day, style::TEXT, ink).truncate())
                .child(line(about, style::META, faint).truncate()),
        )
        .child(line(say::size(version.size), style::META, faint))
        .on_press(rows::on(move |it: &mut Earlier, app, _| it.choose(app, at)))
}
