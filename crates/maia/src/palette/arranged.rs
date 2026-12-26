//! The layouts that were saved, to lay one out or to delete one.

use maia_fs::fuzzy::{Needle, Scratch};
use maia_ui::{IconButton, found, icons, line, style};
use rune::{El, Icon, Key, KeyEvent, Tx};

use super::Typed;
use crate::app::App;
use crate::dialog::News;
use crate::finder::{self, Finder, Finds, How, Row};

/// The layouts there are.
pub struct Layouts {
    /// Return deletes the one that is marked instead of laying it out.
    deletes: bool,
    text: String,
    /// Their names, and what is in them.
    names: Vec<(String, String)>,
}

impl App {
    /// Shows the layouts, to lay one out or to delete one.
    pub fn show_layouts(&mut self, deletes: bool) {
        let layouts = Layouts {
            deletes,
            text: String::new(),
            names: Vec::new(),
        };
        let finder = Finder::new(layouts, self);
        self.show(finder);
    }

    /// Lists the layouts anew where they are shown.
    pub fn look_at_layouts(&mut self) {
        self.in_dialog(|finder: &mut Finder<Layouts>, app| {
            let text = finder.text().to_owned();
            finder.retype(&text, app);
            News::Some
        });
    }
}

impl Layouts {
    fn forget(app: &mut App, name: &str) -> News {
        app.ask_forget_layout(name.to_owned());
        News::Some
    }
}

impl Finds for Layouts {
    const KEY: &'static str = "layouts";
    const SIZE: [f32; 2] = [480.0, 380.0];

    fn label(&self) -> String {
        if self.deletes {
            "Delete a layout".into()
        } else {
            "Load a layout".into()
        }
    }

    fn icon(&self) -> &'static Icon {
        if self.deletes {
            &icons::TRASH_2
        } else {
            &icons::LAYOUT_DASHBOARD
        }
    }

    fn count(&self) -> usize {
        self.names.len()
    }

    fn id(&self, at: usize) -> String {
        self.names
            .get(at)
            .map(|(name, _)| name.clone())
            .unwrap_or_default()
    }

    fn row(&self, app: &App, at: usize, _: &Typed, marked: bool) -> Row {
        let (look, c) = (&app.look, &app.look.colors);
        let Some((name, about)) = self.names.get(at) else {
            return finder::heading(app, "", 0);
        };
        let places = Needle::new(&self.text).places(name);
        let places = places.map(|(_, places)| places).unwrap_or_default();
        let own = name.clone();
        let delete = IconButton::new(
            look,
            format!("layouts/delete/{name}"),
            &icons::TRASH_2,
            format!("Delete {name}"),
        )
        .keys(vec!["Delete".into()])
        .size(24.0)
        .on_press(move |app: &mut App, _: &mut Tx| {
            Self::forget(app, &own);
        })
        .el()
        .group_opacity(if marked { 1.0 } else { 0.0 }, 1.0);
        let parts = vec![
            rune::icon(&icons::LAYOUT_DASHBOARD, 16.0).color(c.quiet),
            found(look, name, &places, style::TEXT, c.ink).shrink(),
            rune::spacer(),
            line(about.clone(), style::META, c.quiet),
            delete,
        ];
        Row::new(format!("{name}, {about}"), parts)
    }

    fn typed(&mut self, app: &mut App, text: &str) {
        text.clone_into(&mut self.text);
        let needle = Needle::new(text);
        let mut scratch = Scratch::default();
        let layouts = app.saved.layouts.iter();
        let fits =
            layouts.filter(|(name, _)| needle.score(name.as_bytes(), &mut scratch).is_some());
        self.names = fits
            .map(|(name, layout)| {
                let tabs = layout.panels.iter().map(|panel| panel.tabs.len()).sum();
                let panels = maia_base::say::count(layout.panels.len(), "panel", "panels");
                let tabs = maia_base::say::count(tabs, "tab", "tabs");
                (name.clone(), format!("{panels}, {tabs}"))
            })
            .collect();
    }

    fn choose(&mut self, app: &mut App, at: usize, _: How, tx: &mut Tx) -> News {
        let Some((name, _)) = self.names.get(at) else {
            return News::None;
        };
        if self.deletes {
            return Self::forget(app, name);
        }
        app.wear_saved(name, tx);
        News::Close
    }

    fn key(&mut self, app: &mut App, at: Option<usize>, event: &KeyEvent, _: &mut Tx) -> News {
        match at.and_then(|at| self.names.get(at)) {
            Some((name, _))
                if event.key == Key::Delete && event.mods.ctrl | self.text.is_empty() =>
            {
                Self::forget(app, name)
            }
            _ => News::None,
        }
    }

    fn nothing(&self, app: &App) -> El {
        finder::nothing(
            app,
            if app.saved.layouts.is_empty() {
                "No layouts yet: Save Layout As keeps this one"
            } else {
                "No layout matches"
            },
        )
    }

    fn keys(&self) -> Vec<(&'static str, &'static str)> {
        if self.deletes {
            vec![("Enter", "Delete"), ("Esc", "Close")]
        } else {
            vec![("Enter", "Load"), ("Delete", "Delete")]
        }
    }
}
