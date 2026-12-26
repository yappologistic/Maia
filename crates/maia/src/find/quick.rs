//! Quick Open: any file of the project by a few letters of its path.

use std::path::{Path, PathBuf};

use maia_find::quick::{MAX_FILES, QuickOpen};
use maia_ui::{Finder, TextField, icons, line, style};
use rune::{Cx, El, KeyEvent, TextEdit, Tx};

use super::rows::{self, hints, nothing, row, rows, status, step};
use super::{name_of, short};
use crate::app::App;
use crate::dialog::{Dialog, News};

const LIST: &str = "quick/list";
/// The rows a sheet shows without scrolling.
const ROWS: usize = 12;

pub(super) struct Quick {
    files: QuickOpen,
    typed: TextEdit,
    at: usize,
}

/// Opens it on the project around the folder in front.
pub(super) fn open(app: &mut App) {
    open_with(app, "");
}

/// Opens it with `text` typed already.
pub(super) fn open_with(app: &mut App, text: &str) {
    let home = app.engines.around.folders.home.clone();
    let tab = app.tab();
    let folder = if tab.is_real() && tab.archive.is_none() {
        tab.path.clone()
    } else {
        home.clone()
    };
    let mut files = QuickOpen::start(
        folder,
        home,
        app.git(),
        app.saved.recents.clone(),
        app.engines.bell.wake(),
    );
    files.ask(text);
    app.show(Quick {
        files,
        typed: TextEdit::new(text),
        at: 0,
    });
}

/// What is done with the file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Here,
    Apart,
    Edit,
}

impl Quick {
    fn path(&self, at: usize) -> Option<PathBuf> {
        let rows = self.files.rows();
        Some(self.files.root()?.join(rows.get(at)?))
    }

    fn choose(&mut self, app: &mut App, at: usize, way: Way) -> News {
        let Some(path) = self.path(at) else {
            return News::Some;
        };
        match way {
            Way::Edit => app.edit_at(path, None),
            Way::Here | Way::Apart => app.show_found(path, false, way == Way::Apart),
        }
        News::Close
    }

    fn changed(&mut self, tx: &mut Tx) {
        self.files.ask(&self.typed.text);
        self.at = 0;
        rows::reveal(tx, LIST, 0);
    }

    fn told(&self, home: &Path) -> String {
        match (self.files.root(), self.files.count()) {
            (Some(root), Some(count)) => {
                let more = if count >= MAX_FILES { "+" } else { "" };
                let files = maia_base::say::number(count as u64);
                let word = if count == 1 { "file" } else { "files" };
                format!("{files}{more} {word} in {}", short(root, home))
            }
            _ => "Listing the project's files…".into(),
        }
    }
}

impl Dialog for Quick {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let count = self.files.rows().len();
        let project = self.files.root().map(name_of);
        let ask = project.map_or_else(
            || "Open a file…".to_owned(),
            |project| format!("Open a file in {project}…"),
        );
        let field = TextField::new(look, "quick/field", &self.typed, "Open a file")
            .hint(ask)
            .icon(&icons::FILE_SEARCH)
            .bare()
            .large()
            .follows(rows::lead(LIST, count, self.at))
            .el(
                |app: &mut App| app.field_in(|quick: &mut Self| &mut quick.typed),
                rows::on(|quick: &mut Self, _, tx| {
                    quick.changed(tx);
                    News::Some
                }),
                |_: &mut App, _: &mut Tx| {},
            );
        let list = if count == 0 {
            nothing(look, self.files.empty_note())
        } else {
            rows(LIST, count, |_, _| rows::ONE, file)
        };
        let home = &app.engines.around.folders.home;
        let keys: [(&[&str], &str); 3] = [
            (&["Enter"], "Show"),
            (&["Ctrl", "Enter"], "New tab"),
            (&["Shift", "Enter"], "Edit"),
        ];
        Finder::new(look, "quick", "Quick Open", field)
            .height(52.0 + 37.0 + rows::high(ROWS, rows::ONE))
            .body([list])
            .foot([status(look, self.told(home))])
            .foot(hints(look, rows::wide(cx), &keys))
            .el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }

    fn key(&mut self, app: &mut App, event: &KeyEvent, tx: &mut Tx) -> News {
        if step(
            &mut self.at,
            self.files.rows().len(),
            event,
            self.typed.text.is_empty(),
        ) {
            rows::reveal(tx, LIST, self.at);
            return News::Some;
        }
        if !rows::is_return(event, tx) {
            return News::None;
        }
        let way = match (event.mods.ctrl, event.mods.shift) {
            (true, _) => Way::Apart,
            (false, true) => Way::Edit,
            (false, false) => Way::Here,
        };
        self.choose(app, self.at, way)
    }

    fn poll(&mut self, _: &mut App, tx: &mut Tx) -> News {
        if !self.files.poll() {
            return News::None;
        }
        self.at = self.at.min(self.files.rows().len().saturating_sub(1));
        tx.instant();
        News::Some
    }
}

fn file(app: &App, at: usize) -> El {
    let Some(quick) = app.dialog_ref::<Quick>() else {
        return rune::el();
    };
    let files = quick.files.rows();
    let Some(path) = files.get(at) else {
        return rune::el();
    };
    let (look, here) = (&app.look, at == quick.at);
    let (ink, faint) = rows::inks(look, here);
    let name = name_of(path);
    let typed = &quick.typed.text;
    let folder = path.parent().map(|folder| folder.display().to_string());
    let folder = line(folder.unwrap_or_default(), style::META, faint)
        .truncate_middle()
        .shrink()
        .min_w(0.0);
    row(look, rows::ONE, here)
        .child(rows::sign(look, path, false, 16.0))
        .child(rows::found(look, &name, typed, style::TEXT, ink).max_w(420.0))
        .child(folder)
        .on_press(rows::on(move |quick: &mut Quick, app, tx| {
            let way = if tx.mods().ctrl {
                Way::Apart
            } else {
                Way::Here
            };
            quick.choose(app, at, way)
        }))
}
