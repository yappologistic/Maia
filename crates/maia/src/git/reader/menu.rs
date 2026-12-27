//! The menu of a changed file.

use std::path::PathBuf;

use maia_git::changed::{Change, ChangedFile};
use maia_ui::icons;
use rune::Tx;

use super::{About, AsOf, Reader};
use crate::app::App;
use crate::git::menus::{act, lead_to, tell_of};
use crate::git::page::{reader_mut, reader_of};
use crate::panels::Id;
use crate::popup::{Hook, Lines};

impl Reader {
    /// The commit that a file is shown as of.
    fn new_side(&self) -> Option<String> {
        match &self.about {
            About::One(told) => Some(told.hash.clone()),
            About::Two(_) => self.comparison().map(|known| known.new.hash.clone()),
        }
    }

    /// Shows the file `at` as it was at the commit.
    pub(super) fn show_as_of(&mut self, at: usize) {
        let of = self.file(at).cloned().zip(self.between.clone());
        let Some(((file, between), hash)) = of.zip(self.new_side()) else {
            return;
        };
        self.at = at;
        let as_of = AsOf::new(&self.repository, &self.wake, between, file, hash);
        self.as_of = Some(as_of);
    }

    fn full_path(&self, file: &ChangedFile) -> PathBuf {
        self.repository.root().join(&file.path)
    }
}

impl App {
    /// What can be done with the file `at` of what the panel `id` shows.
    pub(in crate::git) fn changed_file_menu(&mut self, id: Id, at: usize) {
        let point = self.input.pointed.map(Hook::Point);
        if let Some(path) = reader_of(self, id).and_then(|reader| reader.path_at(at)) {
            self.file_menu(id, at, path, point);
        }
    }

    /// The menu of the file `at`, which is at `path`, once it is known whether that is there.
    pub(in crate::git) fn file_menu(
        &mut self,
        id: Id,
        at: usize,
        path: PathBuf,
        hook: Option<Hook>,
    ) {
        let there = path.clone();
        self.later(
            move || !there.exists(),
            move |app, is_gone, tx| {
                let is_open = app.over.popup.is_some() || app.over.dialog.is_some();
                let reader = reader_of(app, id).filter(|_| !is_open);
                let reader = reader.filter(|it| it.path_at(at).as_ref() == Some(&path));
                if let Some(lines) = reader.and_then(|it| it.file_lines(id, at, is_gone)) {
                    app.open_menu(lines, hook, tx);
                }
            },
        );
    }
}

impl Reader {
    /// Where the file `at` is, or would be.
    pub(in crate::git) fn path_at(&self, at: usize) -> Option<PathBuf> {
        self.file(at).map(|file| self.full_path(file))
    }

    /// The lines of the menu of the file `at`, in the panel `id`. It may have gone since, or not
    /// yet be there.
    fn file_lines(&self, id: Id, at: usize, is_gone: bool) -> Option<Lines> {
        let file = self.file(at)?;
        let path = self.full_path(file);
        let mut lines = Lines::new();
        lead_to(&mut lines, &path, is_gone);
        let name = if file.change == Change::Deleted {
            "View Before It Was Deleted"
        } else {
            "View as of This Commit"
        };
        lines.rule().line(
            act(name, &icons::EYE, false),
            move |app: &mut App, _: &mut Tx| {
                if let Some(reader) = reader_mut(app, id) {
                    reader.show_as_of(at);
                }
            },
        );
        tell_of(&mut lines, path);
        Some(lines)
    }
}
