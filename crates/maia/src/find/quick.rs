//! Quick Open: any file of the project by a few letters of its path.

use std::path::Path;

use maia_base::names;
use maia_find::quick::{MAX_FILES, QuickOpen};
use maia_ui::{icons, line, style};
use rune::{El, Icon, Key, KeyEvent, Mods, Tx};

use super::{name_of, rows};
use crate::app::App;
use crate::dialog::News;
use crate::files::sign;
use crate::finder::{self, Finder, Finds, How, Row, Shown};

pub(super) struct Quick {
    files: QuickOpen,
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
    let files = QuickOpen::start(
        folder,
        home,
        app.git(),
        app.saved.recents.clone(),
        app.engines.bell.wake(),
    );
    let finder = Finder::with(Quick { files }, text, app);
    app.show(finder);
}

impl Quick {
    fn edit(&self, app: &mut App, at: usize) -> News {
        let Some((root, path)) = self.files.root().zip(self.file(at)) else {
            return News::Some;
        };
        app.edit_at(root.join(path), None);
        News::Close
    }

    fn file(&self, at: usize) -> Option<&Path> {
        self.files.rows().nth(at)
    }
}

impl Finds for Quick {
    const KEY: &'static str = "quick";

    fn label(&self) -> String {
        "Open a file".into()
    }

    fn hint(&self, _: &App) -> String {
        match self.files.root() {
            Some(root) => format!("Open a file in {}…", name_of(root)),
            None => "Open a file…".into(),
        }
    }

    fn icon(&self) -> &'static Icon {
        &icons::FILE_SEARCH
    }

    fn count(&self) -> usize {
        self.files.rows().len()
    }

    fn id(&self, at: usize) -> String {
        let file = self.file(at).map(Path::to_string_lossy);
        file.unwrap_or_default().into_owned()
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let Shown { typed, inks, .. } = shown;
        let Some(path) = self.file(at) else {
            return Row::new("", Vec::new());
        };
        let look = &app.look;
        let name = name_of(path);
        let folder = path.parent().map(names::shown).unwrap_or_default();
        let label = if folder.is_empty() {
            name.clone()
        } else {
            format!("{name}, in {folder}")
        };
        let parts = vec![
            sign(look, path, false, 16.0),
            rows::found(&name, typed, style::TEXT, inks).shrink(),
            line(folder, style::META, inks.more)
                .truncate_middle()
                .shrink_by(4.0),
        ];
        Row::new(label, parts)
    }

    fn typed(&mut self, _: &mut App, text: &str) {
        self.files.ask(text);
    }

    fn choose(&mut self, app: &mut App, at: usize, how: How, tx: &mut Tx) -> News {
        if tx.mods().shift {
            return self.edit(app, at);
        }
        match self.files.root().zip(self.file(at)) {
            Some((root, path)) => app.show_found(root.join(path), false, how),
            None => News::Some,
        }
    }

    fn key(&mut self, app: &mut App, at: Option<usize>, event: &KeyEvent, _: &mut Tx) -> News {
        match at {
            Some(at) if event.key == Key::Enter && event.mods == Mods::SHIFT => self.edit(app, at),
            _ => News::None,
        }
    }

    fn poll(&mut self, _: &mut App, _: &mut Tx) -> News {
        News::when(self.files.poll())
    }

    fn waits(&self) -> bool {
        self.files.is_waiting()
    }

    fn nothing(&self, app: &App) -> El {
        finder::nothing(app, self.files.empty_note())
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("Enter", "Show"),
            ("Ctrl+Enter", "New tab"),
            ("Shift+Enter", "Edit"),
        ]
    }

    fn about(&self, app: &App, _: Option<usize>) -> (String, bool) {
        let words = match (self.files.root(), self.files.count()) {
            (Some(root), Some(count)) => {
                let more = if count >= MAX_FILES { "+" } else { "" };
                let files = maia_base::say::number(count as u64);
                let word = if count == 1 { "file" } else { "files" };
                format!("{files}{more} {word} in {}", app.short(root))
            }
            _ => "Listing the project's files…".into(),
        };
        (words, false)
    }
}
