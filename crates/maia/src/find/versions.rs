//! Previous Versions: what the snapshots of the disk still have of a file, to look at and to
//! bring back.

mod preview;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_base::files::free_name;
use maia_base::time::Room;
use maia_base::{mounts, paths, say, the_bin, time};
use maia_find::versions::{Found, Version, Versions, copy_name};
use maia_ops::Task;
use maia_ui::{Button, Dialog as Sheet, Inks, Kind, Look, hairline, icons, line, style};
use rune::{Cx, El, KeyEvent, Tx};

use super::name_of;
use super::rows::{self, TWO, nothing, row, rows_alone, status, step, two};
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
            let copy = copy_name(&self.file, version.taken);
            let to = free_name(paths::above(&self.file), &copy);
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

    /// The versions with what is in the chosen one: beside them, or below in a narrow window.
    fn list_and_preview(&self, app: &App, narrow: bool) -> El {
        let look = &app.look;
        let count = self.versions().len();
        let list = rows_alone(app, LIST, count, self.at, |_, _| TWO, one);
        let filling = |el: El| el.grow(1.0).shrink().min_w(0.0).min_h(0.0);
        let shown = filling(rune::col())
            .key("versions/preview")
            .role("region")
            .label("The version that is chosen")
            .children(self.preview.as_ref().map(|preview| preview.view(app)));
        if narrow {
            let high = rows::high(count.min(3), TWO);
            filling(rune::col())
                .w_full()
                .child(rune::col().w_full().h(high).child(list))
                .child(hairline(look))
                .child(shown.w_full())
        } else {
            filling(rune::row())
                .w_full()
                .items_stretch()
                .child(rune::col().w(300.0).min_h(0.0).child(list))
                .child(rune::el().w(1.0).fill(look.colors.line))
                .child(shown)
        }
    }

    fn foot(&self, look: &Look) -> [El; 3] {
        let locked = self.search.found().and_then(Found::locked_note);
        let into_place = concat!(
            "Puts this version in place of the file, which goes to ",
            the_bin!()
        );
        [
            status(look, locked.unwrap_or_default()),
            Button::new(look, "versions/copy", "Restore as Copy")
                .help("Puts this version beside the file", Vec::new())
                .on_press(rows::on(|it: &mut Self, app, _| it.restore(app, true)))
                .el(),
            Button::new(look, "versions/restore", "Restore")
                .kind(Kind::Main)
                .help(into_place, Vec::new())
                .on_press(rows::on(|it: &mut Self, app, _| it.restore(app, false)))
                .el(),
        ]
    }
}

/// When a version is from, as the person writes dates.
fn day(app: &App, version: &Version) -> String {
    app.dated(moment(version), Room::Wide)
}

fn moment(version: &Version) -> i64 {
    version.taken.unwrap_or(version.modified)
}

impl Dialog for Earlier {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let has_some = !self.versions().is_empty();
        let body = match self.search.found() {
            None => rows::nothing_alone(LIST, nothing(look, "Looking in the snapshots…")),
            Some(_) if has_some => self.list_and_preview(app, rows::wide(cx) < NARROW),
            Some(found) => rows::nothing_alone(LIST, rows::nothing_long(look, &found.empty_note())),
        };
        let mut sheet = Sheet::new(
            look,
            "versions",
            format!("Earlier versions of “{}”", name_of(&self.file)),
        )
        .icon(&icons::HISTORY)
        .width(900.0)
        .flush()
        .body([hairline(look), body]);
        if has_some {
            sheet = sheet.height(620.0).foot(self.foot(look));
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
        .child(two(
            line(day, style::TEXT, ink).truncate(),
            line(about, style::META, faint).truncate(),
        ))
        .child(line(say::size(version.size), style::META, faint))
        .on_press(rows::on(move |it: &mut Earlier, app, _| it.choose(app, at)))
}
