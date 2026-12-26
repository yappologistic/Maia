//! What is in a folder of the path, in a list under it, to go on from there.

use std::path::{Path, PathBuf};

use maia_base::{names, say};
use maia_fs::fuzzy::{Needle, Scratch};
use maia_ui::{file_sign, folder_sign, found, style};
use rune::{El, Key, KeyEvent, Tx};

use super::Typed;
use super::places::read_names;
use crate::app::App;
use crate::dialog::News;
use crate::finder::{self, Finder, Finds, How, Row};
use crate::panels::Id;
use crate::signs;
use crate::tab::Moment;

/// What is in one folder.
pub struct Below {
    panel: Id,
    /// The element it hangs from.
    hook: String,
    folder: PathBuf,
    /// The one of it that the path goes through.
    next: Option<PathBuf>,
    text: String,
    /// `None` until it is read.
    names: Option<Vec<(String, bool)>>,
    shown: Vec<usize>,
    emptied: bool,
}

impl Below {
    fn one(&self, at: usize) -> Option<(&str, bool)> {
        let names = self.names.as_ref()?;
        let (name, folder) = names.get(*self.shown.get(at)?)?;
        Some((name, *folder))
    }

    fn turn(&mut self, folder: PathBuf, next: Option<PathBuf>, app: &mut App) {
        (self.folder, self.next, self.names) = (folder, next, None);
        self.shown.clear();
        self.emptied = true;
        self.read(app);
    }

    fn read(&self, app: &mut App) {
        let (folder, hidden) = (self.folder.clone(), app.settings.show_hidden);
        app.later(
            move || {
                let mut names = read_names(&folder);
                names.retain(|(name, _)| hidden || !name.starts_with('.'));
                names.sort_by(|(one, folder), (other, second)| {
                    second
                        .cmp(folder)
                        .then_with(|| names::natural(one.as_bytes(), other.as_bytes()))
                });
                (folder, names)
            },
            |app, (folder, names), _| {
                app.in_dialog(|finder: &mut Finder<Self>, _| {
                    if finder.kind.folder != folder {
                        return News::None;
                    }
                    finder.kind.names = Some(names);
                    finder.kind.look();
                    finder.mark(0);
                    finder.find_again();
                    News::Some
                });
            },
        );
    }

    fn look(&mut self) {
        let needle = Needle::new(&self.text);
        let mut scratch = Scratch::default();
        let names = self.names.iter().flatten().enumerate();
        let mut fits: Vec<(i32, usize)> = names
            .filter_map(|(at, (name, _))| Some((needle.score(name.as_bytes(), &mut scratch)?, at)))
            .collect();
        if !needle.is_empty() {
            fits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        }
        self.shown = fits.into_iter().map(|(_, at)| at).collect();
    }
}

impl App {
    /// Shows what is in `folder` under the element `hook` of the panel `id`; `next` is the one of
    /// it that the path goes through.
    pub fn look_below(&mut self, id: Id, hook: String, folder: &Path, next: Option<PathBuf>) {
        let below = Below {
            panel: id,
            hook,
            folder: folder.to_path_buf(),
            next,
            text: String::new(),
            names: None,
            shown: Vec::new(),
            emptied: false,
        };
        below.read(self);
        let finder = Finder::new(below, self);
        self.show(finder);
    }
}

impl Finds for Below {
    const KEY: &'static str = "below";
    const SIZE: [f32; 2] = [300.0, 380.0];

    fn label(&self) -> String {
        match &self.names {
            Some(names) => format!("Filter {}", say::count(names.len(), "item", "items")),
            None => "Filter".into(),
        }
    }

    fn under(&self) -> Option<&str> {
        Some(&self.hook)
    }

    fn count(&self) -> usize {
        self.shown.len()
    }

    fn high(&self, _: usize) -> f32 {
        28.0
    }

    fn id(&self, at: usize) -> String {
        self.one(at)
            .map(|(name, _)| name.to_owned())
            .unwrap_or_default()
    }

    fn row(&self, app: &App, at: usize, _: &Typed, _: bool) -> Row {
        let (look, c) = (&app.look, &app.look.colors);
        let Some((name, folder)) = self.one(at) else {
            return finder::heading(app, "", 0);
        };
        let places = Needle::new(&self.text).places(name);
        let places = places.map(|(_, places)| places).unwrap_or_default();
        let on = self
            .next
            .as_ref()
            .is_some_and(|next| *next == self.folder.join(name));
        let ink = if on { c.accent_text } else { c.ink };
        let sign = if folder {
            folder_sign(look, 16.0, None, None)
        } else {
            let kind = maia_fs::kind::Kind::of(name.as_bytes(), false, false);
            file_sign(look, signs::of_kind(kind), 16.0, None)
        };
        let font = if on { style::LABEL } else { style::TEXT };
        Row::new(
            name,
            vec![sign, found(look, name, &places, font, ink).shrink()],
        )
    }

    fn typed(&mut self, _: &mut App, text: &str) {
        text.clone_into(&mut self.text);
        self.look();
    }

    fn choose(&mut self, app: &mut App, at: usize, how: How, _: &mut Tx) -> News {
        let Some((name, folder)) = self.one(at) else {
            return News::None;
        };
        let path = self.folder.join(name);
        match (folder, how) {
            (true, How::Here) => app.go(self.panel, Moment::new(path)),
            (true, How::Aside) => app.new_tab(self.panel, Moment::new(path), false),
            (false, _) => app.open_files(vec![path]),
        }
        News::Close
    }

    fn key(&mut self, app: &mut App, at: Option<usize>, event: &KeyEvent, _: &mut Tx) -> News {
        match event.key {
            Key::Left if event.mods.alt => {
                if let Some(above) = self.folder.parent().map(Path::to_path_buf) {
                    let here = self.folder.clone();
                    self.turn(above, Some(here), app);
                }
            }
            Key::Right if event.mods.alt => {
                let one = at.and_then(|at| self.one(at)).filter(|(_, folder)| *folder);
                if let Some(path) = one.map(|(name, _)| self.folder.join(name)) {
                    self.turn(path, None, app);
                }
            }
            _ => return News::None,
        }
        News::Some
    }

    fn retype(&mut self) -> Option<String> {
        std::mem::take(&mut self.emptied).then(String::new)
    }

    fn settled(&mut self) -> Option<usize> {
        let next = self.next.as_ref()?;
        let is_it = |at: &usize| self.one(*at).is_some_and(|(name, _)| next.ends_with(name));
        (0..self.shown.len()).find(is_it)
    }

    fn nothing(&self, app: &App) -> El {
        let words = match &self.names {
            None => "",
            Some(names) if names.is_empty() => "This folder is empty",
            Some(_) => "Nothing matches",
        };
        finder::nothing(app, words)
    }
}
