//! The menus of the sidebar.

use std::path::PathBuf;

use maia_ui::{Item, icons};
use rune::Tx;

use crate::app::App;
use crate::find;
use crate::panels::Edge;
use crate::place;
use crate::popup::Lines;
use crate::sidebar::Moving;
use crate::sidebar::parts::{Goal, Open};
use crate::tab::Moment;

impl App {
    /// The menu of the row that leads to `goal`.
    pub fn side_menu(&mut self, goal: &Goal, tx: &mut Tx) {
        let mut lines = Lines::new();
        match goal {
            Goal::Timeline => return find::timeline_menu(self, tx),
            Goal::Smart(id) => return find::smart_menu(self, *id, tx),
            Goal::Tag(tag) => return find::tag_menu(self, tag, tx),
            Goal::Path(path) | Goal::Mark(path) => {
                Self::ways_to(goal, path.clone(), &mut lines);
                lines.rule();
                self.bookmark_deeds(path, &mut lines);
                if let Some(volume) = self.volume_at(path) {
                    lines.rule();
                    self.drive_deeds(volume, &mut lines);
                }
                self.whole_trash(path, &mut lines);
            }
            Goal::Share(share) => {
                if let Some(folder) = &share.folder {
                    Self::ways_to(goal, folder.clone(), &mut lines);
                    lines.rule();
                    self.bookmark_deeds(folder, &mut lines);
                    lines.rule();
                }
                self.share_deeds(share, &mut lines);
            }
        }
        self.open_menu(lines, None, tx);
    }

    /// The ways to open `path`, and what one takes of it.
    fn ways_to(goal: &Goal, path: PathBuf, lines: &mut Lines) {
        let open = |open: Open| {
            let goal = goal.clone();
            move |app: &mut Self, _: &mut Tx| app.go_to_goal(&goal, open)
        };
        lines
            .line(
                Item::act("Open").signed(Some(&icons::EXTERNAL_LINK)),
                open(Open::Here),
            )
            .line(
                Item::act("Open in New Tab").signed(Some(&icons::PLUS)),
                open(Open::Apart),
            );
        for (name, icon, edge) in [
            ("Open to the Right", &icons::PANEL_RIGHT, Edge::Right),
            ("Open Below", &icons::PANEL_BOTTOM, Edge::Bottom),
        ] {
            let path = path.clone();
            lines.line(Item::act(name).signed(Some(icon)), move |app, _| {
                let id = app.panels.active();
                app.split(id, Moment::new(path.clone()), edge);
            });
        }
        // The rest is about a folder that is there.
        if place::unmounted(&path).is_some() {
            return;
        }
        let window = path.clone();
        lines.line(
            Item::act("Open in New Window").signed(Some(&icons::APP_WINDOW)),
            move |app, _| app.window_on(std::slice::from_ref(&window)),
        );
        if place::is_drawn(&path) {
            return;
        }
        let (terminal, about) = (path.clone(), path.clone());
        lines
            .rule()
            .line(
                Item::act("Open Terminal Here").signed(Some(&icons::TERMINAL)),
                move |app, _| app.terminal_at(terminal.clone()),
            )
            .line(
                Item::act("Copy Path").signed(Some(&icons::CLIPBOARD_COPY)),
                move |app, tx| {
                    app.copy_path(&path, false, tx);
                },
            )
            .line(
                Item::act("Properties").signed(Some(&icons::INFO)),
                move |app, _| app.properties_of(vec![about.clone()]),
            );
    }

    /// Putting `path` among the bookmarks, moving it there, or taking it away.
    fn bookmark_deeds(&self, path: &std::path::Path, lines: &mut Lines) {
        let marks = &self.saved.bookmarks;
        let own = path.to_path_buf();
        let Some(at) = marks.iter().position(|mark| mark == path) else {
            if !place::is_drawn(path) && place::unmounted(path).is_none() {
                let item = Item::act("Add Bookmark").signed(Some(&icons::BOOKMARK));
                lines.line(item, move |app, _| {
                    if !app.saved.bookmarks.contains(&own) {
                        app.saved.bookmarks.push(own.clone());
                        app.keep_saved();
                    }
                });
            }
            return;
        };
        let last = marks.len() - 1;
        for (name, icon, to, off) in [
            ("Move Up", &icons::ARROW_UP, at.saturating_sub(1), at == 0),
            ("Move Down", &icons::ARROW_DOWN, at + 2, at == last),
        ] {
            let item = Item::act(name).signed(Some(icon)).off_when(off);
            lines.line(item, move |app, _| {
                app.move_bookmark(Moving { from: at, to });
            });
        }
        let item = Item::act("Remove Bookmark").signed(Some(&icons::X));
        lines.line(item, move |app, _| {
            app.saved.bookmarks.retain(|mark| *mark != own);
            app.keep_saved();
        });
    }

    fn whole_trash(&self, path: &std::path::Path, lines: &mut Lines) {
        if place::bin(path, &self.engines.around.trash) == Some(path) {
            lines
                .rule()
                .offer_all(self, &[maia_config::Command::EmptyTrash]);
        }
    }
}
