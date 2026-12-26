//! Tidy Folder: sorts the files of a folder into folders in it, by kind or by month.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use maia_media::exif;
use maia_ops::tidy::{By, Plans};
use maia_ui::{Button, Dialog as Sheet, Kind, Segments, hairline, icons, line, style, words};
use rune::{Cx, El, KeyEvent, Tx};

use super::name_of;
use super::rows::{self, ONE, nothing, row, rows, status};
use crate::app::App;
use crate::dialog::{Dialog, News};

const LIST: &str = "tidy/list";

struct Tidy {
    folder: PathBuf,
    by: By,
    plans: Option<Result<Plans, String>>,
    looking: Receiver<Result<Plans, String>>,
}

pub(super) fn open(app: &mut App) {
    let folder = app.tab().path.clone();
    let place = folder.clone();
    let looking = app.engines.long_errand(move || {
        let taken = |photo: &std::path::Path| {
            let [year, month, ..] = exif::read(photo)?.taken?;
            Some((i32::try_from(year).ok()?, month))
        };
        Plans::of(&place, taken).map_err(|error| maia_base::say::error(&error))
    });
    app.show(Tidy {
        folder,
        by: By::Kind,
        plans: None,
        looking,
    });
}

impl Tidy {
    fn plans(&self) -> Option<&Plans> {
        self.plans.as_ref()?.as_ref().ok()
    }

    fn go(&self, app: &mut App) -> News {
        let Some(task) = self.plans().and_then(|plans| plans.task(self.by)) else {
            return News::None;
        };
        let done = format!("Tidied {}", name_of(&self.folder));
        app.start(task, Some(done));
        News::Close
    }
}

impl Dialog for Tidy {
    fn view(&self, app: &App, _: &mut Cx<App>) -> El {
        let look = &app.look;
        let c = &look.colors;
        let count = self.plans().map_or(0, |plans| plans.moves(self.by).len());
        let list = match &self.plans {
            None => rows::nothing_alone(LIST, nothing(look, "Looking at the files…")),
            Some(Err(why)) => {
                let why = format!("Can't read this folder: {why}");
                let why = words(why, style::TEXT, c.danger);
                let why = rune::row().w_full().px(20.0).py(24.0).child(why);
                rows::nothing_alone(LIST, why)
            }
            Some(Ok(plans)) if count == 0 => {
                rows::nothing_alone(LIST, nothing(look, &plans.status(self.by)))
            }
            // There is nothing to choose, so the keys scroll it.
            Some(Ok(_)) => rows(LIST, count, |_, _| ONE, one)
                .label("Where each file goes")
                .focusable(true)
                .autofocus(),
        };
        let told = self.plans().filter(|_| count > 0);
        let told = told.map(|plans| plans.status(self.by)).unwrap_or_default();
        let by = Segments::new(
            look,
            "tidy/by",
            "Sort into folders",
            ["By Kind", "Photos by Month"],
            usize::from(self.by == By::Month),
        )
        .el(|app: &mut App, at, _: &mut Tx| {
            if let Some(it) = app.dialog_as::<Self>() {
                it.by = if at == 0 { By::Kind } else { By::Month };
            }
        });
        Sheet::new(
            look,
            "tidy",
            format!("Tidy “{}”", app.name_of_path(&self.folder)),
        )
        .about("Each file goes into the folder beside it. Undo puts them all back.")
        .icon(&icons::WAND_SPARKLES)
        .width(560.0)
        .height(520.0)
        .flush()
        .body([
            rune::row().w_full().px(18.0).pb(12.0).child(by),
            hairline(look),
            list,
        ])
        .foot([
            status(look, told),
            Button::new(look, "tidy/no", "Cancel")
                .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
                .el(),
            Button::new(look, "tidy/yes", "Tidy")
                .kind(Kind::Main)
                .off(count == 0)
                .on_press(rows::on(|it: &mut Self, app, _| it.go(app)))
                .el(),
        ])
        .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if rows::is_return(event, tx) {
            return self.go(app);
        }
        News::None
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        let Ok(plans) = self.looking.try_recv() else {
            return News::None;
        };
        self.plans = Some(plans);
        rows::take_keyboard(tx, LIST);
        tx.instant();
        News::Some
    }
}

fn one(app: &App, at: usize) -> El {
    let Some(it) = app.dialog_ref::<Tidy>() else {
        return rune::el();
    };
    let Some(to) = it.plans().and_then(|plans| plans.moves(it.by).get(at)) else {
        return rune::el();
    };
    let look = &app.look;
    let c = &look.colors;
    let name = name_of(&to.file);
    // A month that the photo does not say itself is a guess, and says so.
    let guessed = to
        .guessed
        .then(|| line("by file date", style::META, c.quiet));
    row(look, ONE, false)
        .child(rows::sign(look, &to.file, false, 16.0))
        .child(
            line(name, style::TEXT, c.ink)
                .truncate_middle()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children(guessed)
        .child(rune::icon(&icons::ARROW_RIGHT, 13.0).color(c.faint))
        .child(rows::sign(look, &it.folder.join(&to.into), true, 16.0))
        .child(
            line(to.into.clone(), style::TEXT, c.ink)
                .w(104.0)
                .truncate(),
        )
}
