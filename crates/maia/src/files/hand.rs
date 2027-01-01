//! Files handed to other programs: a mail, the editor, the desktop's wallpaper.

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use maia_base::say;
use maia_base::work::Cancel;
use maia_desktop::editor::{self, Editor};
use maia_desktop::send::mail;
use maia_desktop::wallpaper;
use maia_ops::scrub;

use super::common::name;
use crate::app::App;
use crate::place;

/// Files opened in the editor at once. More are a slip of the hand.
const MOST_EDITED: usize = 20;

impl App {
    /// Where copies for a moment go: a folder that goes with the session, where there is one.
    pub(super) fn passing_folder(&self) -> PathBuf {
        let runtime = self.engines.around.folders.runtime.clone();
        runtime.unwrap_or_else(std::env::temp_dir)
    }

    /// Opens a new mail with the files that are chosen, photos without their place when the
    /// person wants that.
    pub(super) fn email(&mut self) {
        let Some(files) = self.files_on_disk("Choose files to send first") else {
            return;
        };
        let clean =
            self.settings.share_without_place && files.iter().any(|file| scrub::applies(file));
        let launcher = Arc::clone(&self.engines.launcher);
        let (folder, tools) = (self.passing_folder(), self.engines.around.tools.clone());
        self.later(
            move || {
                let files = if clean {
                    scrub::copies(&files, &folder, &tools, &Cancel::new())
                        .map_err(|error| say::error(&error))?
                } else {
                    files
                };
                mail::write(&launcher, &files)
            },
            move |app, sent, _| match sent {
                Ok(()) if clean => app
                    .notices
                    .say("Opening a new mail, the photos without their place"),
                Ok(()) => app.notices.say("Opening a new mail"),
                Err(why) => app.notices.complain(why),
            },
        );
    }

    /// Turns on or off that photos are shared without their place.
    pub(super) fn toggle_share_place(&mut self) {
        let on = !self.settings.share_without_place;
        self.settings.share_without_place = on;
        self.keep_settings();
        self.notices.say(if on {
            "Photos are shared without their place and camera"
        } else {
            "Photos are shared as they are"
        });
    }

    /// Opens what is chosen, or this folder, in the editor.
    pub(super) fn edit_chosen(&mut self) {
        if self.tab().archive.is_some() {
            return self.notices.say("Extract it from the archive first");
        }
        let mut paths = self.tab().targets();
        if paths.is_empty() && self.tab().is_real() {
            paths.push(self.tab().path.clone());
        }
        if paths.len() > MOST_EDITED {
            self.notices.say(format!("Opened the first {MOST_EDITED}"));
        }
        paths.truncate(MOST_EDITED);
        for path in paths {
            let known = self.files.line.as_ref();
            let line = known.filter(|(known, _)| *known == path);
            let line = line.map(|(_, line)| *line);
            self.edit_at(path, line);
        }
    }

    /// What the file manager of the system would show: the first that is chosen, or this folder.
    /// `None` where neither is on a disk, as with a drive that is not connected.
    pub(crate) fn for_the_system(&self) -> Option<PathBuf> {
        let tab = self.tab();
        let first = || tab.targets().into_iter().next();
        if tab.shows_drives() {
            return first().filter(|drive| place::unmounted(drive).is_none());
        }
        if tab.is_gathered {
            return Some(tab.path.clone());
        }
        tab.is_real()
            .then(|| first().unwrap_or_else(|| tab.path.clone()))
    }

    /// Shows that in the file manager of the system.
    pub(super) fn show_in_system(&mut self) {
        let Some(path) = self.for_the_system() else {
            return self
                .notices
                .say("Only what is on a disk can be shown there");
        };
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            let shown = launcher.show_in_system(&path);
            shown
                .err()
                .map(|why| format!("Couldn't show {}: {why}", name(&path)))
        }));
    }

    /// Starts the program that is chosen with the rights of an administrator, once the system has
    /// asked. That a person says no there is no mistake.
    pub(super) fn run_as_administrator(&mut self) {
        let targets = self.tab().targets();
        let [path] = targets.as_slice() else {
            return self.notices.say("Choose one program");
        };
        let path = path.clone();
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            let started = launcher.run_as_administrator(&path);
            started
                .err()
                .map(|why| format!("Couldn't run {}: {why}", name(&path)))
        }));
    }

    /// Shows the system's own dialog of what is known of what is chosen, or of this folder.
    pub(super) fn system_properties(&mut self) {
        let Some(first) = self.for_the_system() else {
            return self
                .notices
                .say("Only what is on a disk can be shown there");
        };
        let mut paths = self.tab().targets();
        paths.retain(|path| place::unmounted(path).is_none());
        if paths.is_empty() {
            paths.push(first);
        }
        self.system_properties_of(paths);
    }

    /// The same of `paths`.
    pub(super) fn system_properties_of(&mut self, paths: Vec<PathBuf>) {
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            let shown = launcher.system_properties(&paths);
            shown
                .err()
                .map(|why| format!("Couldn't show the properties: {why}"))
        }));
    }

    /// Opens `path` in the editor, at `line` when that is known, or with the program that opens
    /// such files when there is no editor.
    pub fn edit_at(&mut self, path: PathBuf, line: Option<u32>) {
        let tools = &self.engines.around.tools;
        let setting = &self.settings.editor;
        let editor = Editor::find(setting, &editor::from_environment(), tools);
        let launcher = Arc::clone(&self.engines.launcher);
        self.launching.push(self.engines.errand(move || {
            let opened = match &editor {
                Some(editor) => editor.open(&launcher, &path, line),
                None => launcher.open(&path, None),
            };
            let by = editor.map(|editor| format!(" in {}", editor.label));
            let by = by.unwrap_or_default();
            opened
                .err()
                .map(|why| format!("Couldn't open {}{by}: {why}", name(&path)))
        }));
    }

    /// Makes the picture that is chosen the wallpaper.
    pub(super) fn set_wallpaper(&mut self) {
        let Some(files) = self.files_on_disk("Choose one picture first") else {
            return;
        };
        let is_picture = |file: &PathBuf| {
            let extension = file.extension().unwrap_or_default().to_string_lossy();
            wallpaper::is_wallpaper(&extension)
        };
        let [picture] = files.as_slice() else {
            return self.notices.say("Choose one picture first");
        };
        if !is_picture(picture) {
            return self.notices.say("Choose one picture first");
        }
        let picture = picture.clone();
        let around = &self.engines.around;
        let (session, tools) = (around.session.clone(), around.tools.clone());
        self.write_then(
            "Setting the wallpaper".to_owned(),
            move || wallpaper::set(&session, &tools, &picture),
            |app, set, _| match set {
                Ok(()) => app.notices.say("The wallpaper is set"),
                Err(why) => app.notices.complain(why),
            },
        );
    }
}
