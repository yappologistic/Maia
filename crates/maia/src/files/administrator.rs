//! The question whether something that was refused is done as administrator.

use std::path::PathBuf;

use maia_base::the_bin;
use maia_ops::administrator::Errand;
use maia_ops::{Task, administrator};
use maia_ui::{Button, Dialog as Sheet, Kind, icons};
use rune::{Cx, El, Tx};

use super::common::{name, names};
use crate::app::App;
use crate::ask::warns;
use crate::dialog::Dialog;

/// The names that are listed. The rest are counted.
const SEEN: usize = 5;

struct Ask {
    errand: Errand,
}

/// The question, what will happen, the word on the button, and what it is about.
fn said(app: &App, errand: &Errand) -> (String, String, &'static str, Vec<PathBuf>) {
    let what = |paths: &[PathBuf]| match paths {
        [one] => format!("“{}”", name(one)),
        many => maia_base::say::count(many.len(), "item", "items"),
    };
    match errand {
        Errand::Copy(paths, into) => (
            format!(
                "Copy {} to {} as administrator?",
                what(paths),
                app.name_of_path(into)
            ),
            administrator::COPIED.to_owned(),
            "Copy",
            paths.clone(),
        ),
        Errand::Move(paths, into) => (
            format!(
                "Move {} to {} as administrator?",
                what(paths),
                app.name_of_path(into)
            ),
            administrator::MOVED.to_owned(),
            "Move",
            paths.clone(),
        ),
        Errand::Delete(things) => {
            let paths: Vec<PathBuf> = things.iter().map(|it| it.path().to_owned()).collect();
            (
                format!("Delete {} for good as administrator?", what(&paths)),
                concat!("This cannot be undone. Nothing goes to ", the_bin!(), ".").into(),
                "Delete",
                paths,
            )
        }
        Errand::NewFolder(path) => (
            format!("Make the folder “{}” as administrator?", name(path)),
            "It will belong to the administrator.".into(),
            "Make",
            Vec::new(),
        ),
        Errand::NewFile(path) => (
            format!("Make the file “{}” as administrator?", name(path)),
            "It will belong to the administrator.".into(),
            "Make",
            Vec::new(),
        ),
        Errand::Rename(from, to) => (
            format!("Rename “{}” as administrator?", name(from)),
            format!("It will be called “{}”.", name(to)),
            "Rename",
            Vec::new(),
        ),
        Errand::Permissions { paths, deep, .. } => (
            format!("Change permissions of {} as administrator?", what(paths)),
            if *deep {
                "Everything inside is changed too.".into()
            } else {
                String::new()
            },
            "Change",
            paths.clone(),
        ),
    }
}

impl Dialog for Ask {
    fn view(&self, app: &App, cx: &mut Cx<App>) -> El {
        let look = &app.look;
        let (title, about, verb, paths) = said(app, &self.errand);
        let kind = match self.errand {
            Errand::Delete(_) => Kind::Danger,
            _ => Kind::Main,
        };
        let listed = (paths.len() > 1).then(|| names(look, &paths, SEEN));
        let no = Button::new(look, "administrator/no", "Cancel")
            .on_press(|app: &mut App, _: &mut Tx| app.close_dialog())
            .el();
        let yes = Button::new(look, "administrator/yes", verb)
            .kind(kind)
            .on_press(|app: &mut App, _: &mut Tx| {
                let errand = app.dialog_as::<Self>().map(|it| it.errand.clone());
                app.close_dialog();
                if let Some(errand) = errand {
                    let done = Task::Administrator(errand.clone()).label().done();
                    app.start(Task::Administrator(errand), Some(done));
                }
            })
            .el();
        let sheet = Sheet::new(look, "administrator", title)
            .icon(&icons::SHIELD)
            .about(about)
            .width(440.0)
            .alert()
            .stamp(crate::welcome::stamp(app, cx))
            .body(listed);
        // It comes a moment after it was asked for, and Undo takes none of it back.
        warns(look, sheet, no, [yes]).el(|app: &mut App, _: &mut Tx| app.close_dialog())
    }
}

impl App {
    /// Asks whether `errand` is done as administrator. The system asks for the password then.
    pub fn ask_administrator(&mut self, errand: Errand) {
        self.later(
            move || errand.as_seen_now(),
            |app, errand, _| app.show_next(Ask { errand }),
        );
    }
}
