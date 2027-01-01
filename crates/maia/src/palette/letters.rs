//! Marks: a letter for a place, to go back there with two keys.

use std::path::PathBuf;

use maia_ui::{IconButton, chord, icons, key_caps, line, style};
use rune::{El, Key, KeyEvent, Tx};

use crate::app::App;
use crate::dialog::News;
use crate::find::rows;
use crate::finder::{self, Finder, Finds, How, Row, Shown};
use crate::keys;
use crate::place;

/// The marks there are, to set another or to go to one.
pub struct Marks {
    /// What a letter is set for; `None` to go to one.
    sets: Option<PathBuf>,
    /// Those there are, and whether each is still there.
    marks: Vec<(String, PathBuf, bool)>,
}

impl App {
    /// What a mark set now would hold: the file the keyboard is at, or the folder.
    fn to_mark(&self) -> Option<PathBuf> {
        let tab = self.tab();
        if !tab.is_real() {
            return None;
        }
        let at = tab.choice.cursor;
        let file = at.filter(|id| tab.item(*id).is_some_and(|item| !item.is_folder()));
        Some(
            file.and_then(|id| tab.path_of(id))
                .unwrap_or_else(|| tab.path.clone()),
        )
    }

    /// Asks for a letter: to set a mark, or to go to one.
    pub fn show_marks(&mut self, sets: bool) {
        let to = if sets { self.to_mark() } else { None };
        if sets && to.is_none() {
            self.notices.say("There is nothing here to mark");
            return;
        }
        let saved = self.saved.marks.iter();
        let marks: Vec<_> = saved
            .map(|(key, path)| (key.clone(), path.clone(), true))
            .collect();
        let mut gone: Vec<PathBuf> = marks.iter().map(|(_, path, _)| path.clone()).collect();
        self.later(
            move || {
                gone.retain(|path| !path.exists());
                gone
            },
            |app, gone, _| {
                app.in_dialog(|finder: &mut Finder<Marks>, _| {
                    // One may have been forgotten since they were asked for.
                    for (_, path, there) in &mut finder.kind.marks {
                        *there = !gone.contains(path);
                    }
                    News::Some
                });
            },
        );
        let finder = Finder::new(Marks { sets: to, marks }, self);
        self.show(finder);
    }
}

impl Marks {
    fn go(app: &mut App, path: PathBuf) {
        let id = app.panels.active();
        app.later(
            move || {
                let there = path.exists();
                (path, there)
            },
            move |app, (path, there), _| {
                if there {
                    app.go_or_show(id, path);
                } else {
                    let what = format!("“{}” is not there any more", place::name(&path));
                    app.notices.complain(what);
                }
            },
        );
    }

    fn letter(&mut self, letter: char, app: &mut App) -> News {
        let key = letter.to_lowercase().to_string();
        if let Some(path) = self.sets.take() {
            let words = format!(
                "Marked “{}” as {}",
                app.name_of_path(&path),
                key.to_uppercase()
            );
            app.notices.say(words);
            app.saved.marks.insert(key, path);
            app.keep_saved();
            return News::Close;
        }
        let Some(path) = app.saved.marks.get(&key).cloned() else {
            let words = format!("Nothing is marked {}", key.to_uppercase());
            app.notices.say(words);
            return News::Some;
        };
        Self::go(app, path);
        News::Close
    }

    fn forget(&mut self, at: usize, app: &mut App) {
        if at < self.marks.len() {
            let (key, ..) = self.marks.remove(at);
            app.saved.marks.remove(&key);
            app.keep_saved();
        }
    }
}

impl Finds for Marks {
    const KEY: &'static str = "marks";
    const WIDTH: f32 = 480.0;
    const TYPES: bool = false;

    fn label(&self) -> String {
        "Marks".into()
    }

    fn title(&self) -> Option<String> {
        Some(
            if self.sets.is_some() {
                "Set a Mark"
            } else {
                "Go to a Mark"
            }
            .into(),
        )
    }

    fn lead(&self, app: &App) -> String {
        match &self.sets {
            Some(path) => format!("Press a letter for {}", app.short(path)),
            None => "Press its letter".into(),
        }
    }

    fn count(&self) -> usize {
        self.marks.len()
    }

    fn id(&self, at: usize) -> String {
        self.marks
            .get(at)
            .map(|(key, ..)| key.clone())
            .unwrap_or_default()
    }

    fn row(&self, app: &App, at: usize, shown: Shown<'_>) -> Row {
        let inks = shown.inks;
        let look = &app.look;
        let Some((key, path, there)) = self.marks.get(at) else {
            return finder::heading(app, "", 0);
        };
        let letter = key.to_uppercase();
        let name = app.name_of_path(path);
        let above = path
            .parent()
            .map(|above| app.short(above))
            .unwrap_or_default();
        let ink = if *there { inks.name } else { inks.off };
        let more = if *there {
            above
        } else {
            "Not there any more".to_owned()
        };
        let own = key.clone();
        let on_row = &look.in_mac_row(shown.marked, true);
        let forget = IconButton::new(
            on_row,
            format!("marks/forget/{key}"),
            &icons::X,
            format!("Forget {letter}"),
        )
        .keys(vec!["Delete".into()])
        .size(24.0)
        .on_press(move |app: &mut App, _: &mut Tx| {
            app.in_dialog(|finder: &mut Finder<Self>, app| {
                let at = finder.kind.marks.iter().position(|(key, ..)| *key == own);
                if let Some(at) = at {
                    finder.kind.forget(at, app);
                }
                News::Some
            });
        })
        .el()
        .group_opacity(0.0, 1.0);
        let label = format!("{letter}, {name}, {more}");
        let parts = vec![
            // Letters are not all as wide.
            rune::row().w(24.0).child(key_caps(on_row, &[letter])),
            line(name, style::TEXT, ink).shrink(),
            rows::behind_name(line(more, style::META, inks.more).truncate_head()),
            rune::spacer(),
            forget,
        ];
        Row::new(label, parts)
    }

    fn typed(&mut self, _: &mut App, _: &str) {}

    fn choose(&mut self, app: &mut App, at: usize, _: How, _: &mut Tx) -> News {
        let Some((key, ..)) = self.marks.get(at) else {
            return News::None;
        };
        // While one is set, a press on a mark takes its letter for the new place.
        key.chars()
            .next()
            .map_or(News::None, |letter| self.letter(letter, app))
    }

    fn key(&mut self, app: &mut App, at: Option<usize>, event: &KeyEvent, _: &mut Tx) -> News {
        match (&event.key, at) {
            (Key::Text(typed), _) if keys::types(event.mods) => {
                let letter = typed.chars().next().filter(char::is_ascii_alphabetic);
                letter.map_or(News::None, |letter| self.letter(letter, app))
            }
            (Key::Delete, Some(at)) => {
                self.forget(at, app);
                News::Some
            }
            _ => News::None,
        }
    }

    fn nothing(&self, app: &App) -> El {
        let words = if self.sets.is_some() {
            "No marks yet".to_owned()
        } else {
            let caps = keys::caps(&app.keymap, maia_config::Command::SetMark).join("+");
            let caps = chord(&caps);
            if caps.is_empty() {
                "No marks yet: Set Mark makes one".to_owned()
            } else {
                format!("No marks yet: {caps} and a letter sets one")
            }
        };
        finder::nothing(app, &words)
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        if self.sets.is_some() {
            vec![("Esc", "Close")]
        } else {
            vec![("Enter", "Go"), ("Delete", "Forget"), ("Esc", "Close")]
        }
    }
}
