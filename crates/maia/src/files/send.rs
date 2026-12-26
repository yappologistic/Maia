//! Copy To and Move To: a folder is asked for, and what is chosen goes there.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use maia_ops::{Conflict, Task, destination};

use super::common::name;
use crate::app::App;
use crate::palette::Pick;

impl App {
    /// Asks where what is chosen is copied or moved.
    pub(super) fn send_to(&mut self, moving: bool) {
        let archive = self.tab().archive.clone();
        let paths = self.tab().targets();
        if moving && archive.is_some() {
            return self.notices.say("Extract it from the archive first");
        }
        if paths.is_empty() || archive.is_none() && !self.tab().is_real() {
            return self.notices.say(if moving {
                "Choose what to move first"
            } else {
                "Choose what to copy first"
            });
        }
        let what = match paths.as_slice() {
            [one] => format!("“{}”", name(one)),
            many => super::common::what(many),
        };
        // What comes out of an archive can go into any folder.
        let sources = if archive.is_some() {
            Vec::new()
        } else {
            paths.clone()
        };
        let trash = self.engines.around.trash.clone();
        self.pick_folder(Pick {
            title: format!("{} {what} To", if moving { "Move" } else { "Copy" }),
            yes: if moving { "Move here" } else { "Copy here" },
            refuses: Arc::new(move |into| destination::refusal(&sources, into, moving, &trash)),
            then: Box::new(move |app, into, _| {
                let Some(archive) = archive else {
                    return app.transfer(paths, into, moving, Conflict::Ask);
                };
                app.saved.note_destination(&into);
                app.keep_saved();
                let paths = App::inside(&archive, paths);
                let done = format!("Extracted to {}", app.name_of_path(&into));
                app.start(
                    Task::Extract {
                        archive,
                        paths,
                        into,
                    },
                    Some(done),
                );
            }),
        });
    }
}
