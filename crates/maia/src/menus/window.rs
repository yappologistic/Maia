//! The menus of the window: the main one, the quick one, those of tabs, of the path and of the
//! way back.

use std::path::PathBuf;

use maia_config::Command;
use maia_fs::look::ViewSettings;
use maia_ui::{Item, icons};
use rune::Tx;

use crate::app::App;
use crate::palette::sign;
use crate::panels::Id;
use crate::place;
use crate::popup::{Hook, Lines};
use crate::tab::Moment;

/// Places offered on the way back and forward, and recent ones below them.
const WAY: usize = 15;
const RECENT: usize = 10;

impl App {
    pub(super) fn main_lines(&self) -> Lines {
        let mut lines = Lines::new();
        let mut layouts = Lines::new();
        for name in self.saved.layouts.keys() {
            let own = name.clone();
            layouts.line(Item::act(name.clone()), move |app, tx| {
                app.wear_saved(&own, tx);
            });
        }
        layouts.rule().offer_all(
            self,
            &[
                Command::SaveLayout,
                Command::LoadLayout,
                Command::DeleteLayout,
            ],
        );
        let mut setup = Lines::new();
        setup.offer_all(
            self,
            &[
                Command::Install,
                Command::SetDefault,
                Command::CheckUpdates,
                Command::OpenConfig,
                Command::RevealConfig,
                Command::Uninstall,
            ],
        );
        let mut help = Lines::new();
        help.offer_all(
            self,
            &[
                Command::Welcome,
                Command::WhatsNew,
                Command::Hints,
                Command::About,
            ],
        );
        lines
            .offer_all(
                self,
                &[Command::NewWindow, Command::NewTab, Command::ReopenTab],
            )
            .more("Layouts", Some(sign(Command::LoadLayout)), layouts)
            .rule()
            .offer_all(
                self,
                &[Command::Palette, Command::GoTo, Command::ConnectServer],
            )
            .rule()
            .offer_all(self, &[Command::Transfers, Command::UndoHistory])
            .rule()
            .offer_all(self, &[Command::ChooseTheme, Command::Options])
            .more("Setup", Some(sign(Command::Install)), setup)
            .more("Help", Some(sign(Command::About)), help)
            .rule()
            .offer_all(self, &[Command::Quit]);
        lines
    }

    /// The commands the person starred, and how the folder is shown.
    pub(super) fn quick_lines(&self) -> Lines {
        let mut lines = Lines::new().searched();
        for id in &self.saved.quick {
            let Some(command) = Command::from_id(id) else {
                continue;
            };
            let title = command.info().title;
            // What is on has a check beside it: it need not say that it is turned.
            let name = title.strip_prefix("Toggle ").unwrap_or(title);
            lines.named(self, command, Some(sign(command)), name);
        }
        if self.saved.quick.is_empty() {
            let item = Item::act("Star Commands to Have Them Here").signed(Some(&icons::STAR));
            lines.line(item, |app, tx| app.run(Command::Palette, tx));
        }
        let view = &self.tab().settings;
        let shown = |name: &str, on: bool, turn: fn(&mut ViewSettings)| {
            let item = Item::act(name).turned(on);
            (item, move |app: &mut Self, _: &mut Tx| {
                let tab = app.tab_mut();
                turn(&mut tab.settings);
                tab.refresh();
            })
        };
        let folders = shown("Folders", view.show_folders, |view| {
            view.show_folders = !view.show_folders;
            // With neither there would be nothing.
            view.show_files |= !view.show_folders;
        });
        let files = shown("Files", view.show_files, |view| {
            view.show_files = !view.show_files;
            view.show_folders |= !view.show_files;
        });
        let mut which = Lines::new();
        which
            .line(folders.0, folders.1)
            .line(files.0, files.1)
            .rule()
            .named(self, Command::ToggleHidden, None, "Hidden Files")
            .named(self, Command::ToggleSystem, None, "System Files")
            .rule()
            .offer(self, Command::TypesFilter, None);
        let mut more = vec![
            Command::ContentSearch,
            Command::SavedView,
            Command::ToggleInspector,
            Command::ClosePanel,
        ];
        more.retain(|command| !self.saved.quick.iter().any(|id| id == command.info().id));
        lines
            .rule()
            .more("Show As", Some(&icons::LAYOUT_GRID), self.show_as())
            .more("Order By", Some(&icons::ARROW_DOWN_A_Z), self.orders())
            .more("Group By", Some(&icons::GROUP), self.groups())
            .more("What Is Listed", Some(&icons::LIST_FILTER), which)
            .rule()
            .offer_all(self, &more);
        lines
    }

    /// The menu of the tab in front.
    pub fn tab_menu(&mut self, tx: &mut Tx) {
        let mut lines = Lines::new();
        let pinned = self.tab().pinned;
        lines
            .offer_all(self, &[Command::NewTab, Command::DuplicateTab])
            .named(
                self,
                Command::PinTab,
                Some(if pinned { &icons::PIN_OFF } else { &icons::PIN }),
                if pinned { "Unpin Tab" } else { "Pin Tab" },
            )
            .offer_all(self, &[Command::MoveTabLeft, Command::MoveTabRight])
            .rule()
            .offer_all(
                self,
                &[
                    Command::OpenTabInWindow,
                    Command::SplitRight,
                    Command::SplitBottom,
                ],
            )
            .rule()
            .offer_all(self, &[Command::CloseTab]);
        let mut close = Lines::new();
        close
            .named(self, Command::CloseOtherTabs, None, "Others")
            .named(self, Command::CloseRightTabs, None, "To the Right")
            .named(self, Command::CloseLeftTabs, None, "To the Left")
            .named(self, Command::CloseAllTabs, None, "All");
        lines
            .more("Close Tabs", Some(&icons::X), close)
            .offer_all(self, &[Command::ReopenTab]);
        self.open_menu(lines, None, tx);
    }

    /// The menu of the row of tabs, beside the tabs.
    pub fn strip_menu(&mut self, panel: Id, tx: &mut Tx) {
        self.panels.focus(panel);
        let mut lines = Lines::new();
        lines
            .offer_all(
                self,
                &[Command::NewTab, Command::ReopenTab, Command::TabSearch],
            )
            .rule()
            .offer_all(self, &[Command::CloseAllTabs]);
        self.open_menu(lines, None, tx);
    }

    /// The menu of a folder in the path of the panel `id`.
    pub fn crumb_menu(&mut self, id: Id, path: PathBuf, tx: &mut Tx) {
        self.panels.focus(id);
        let mut lines = Lines::new();
        if !place::is_drawn(&path) {
            let (plain, in_quotes) = (path.clone(), path.clone());
            let terminal = path.clone();
            lines
                .line(
                    Item::act("Copy Path").signed(Some(&icons::CLIPBOARD_COPY)),
                    move |app, tx| {
                        app.copy_path(&plain, false, tx);
                    },
                )
                .line(Item::act("Copy Path in Quotes"), move |app, tx| {
                    app.copy_path(&in_quotes, true, tx);
                })
                .rule()
                .line(
                    Item::act("Open Terminal Here").signed(Some(&icons::TERMINAL)),
                    move |app, _| app.terminal_at(terminal.clone()),
                );
        }
        let tab = path.clone();
        lines
            .line(
                Item::act("Open in New Tab").signed(Some(&icons::PLUS)),
                move |app, _| app.new_tab(id, Moment::new(tab.clone()), true),
            )
            .line(
                Item::act("Open in New Window").signed(Some(&icons::APP_WINDOW)),
                move |app, _| app.window_on(std::slice::from_ref(&path)),
            )
            .rule()
            .command(self, Command::AddressBar, Some(sign(Command::AddressBar)))
            .line(
                Item::act("Short Path").turned(self.settings.compact_paths),
                |app, _| {
                    app.settings.compact_paths = !app.settings.compact_paths;
                    app.keep_settings();
                },
            )
            .line(
                Item::act("Folders as Buttons").turned(self.settings.breadcrumbs),
                |app, _| {
                    app.settings.breadcrumbs = !app.settings.breadcrumbs;
                    app.keep_settings();
                },
            );
        self.open_menu(lines, None, tx);
    }

    /// The menu of Back or Forward in the panel `id`: the places on that way, and recent ones.
    pub fn way_menu(&mut self, id: Id, back: bool, tx: &mut Tx) {
        self.panels.focus(id);
        let Some(tab) = self.tab_of(id) else { return };
        let way: Vec<PathBuf> = if back {
            tab.past
                .behind()
                .take(WAY)
                .map(|it| it.path.clone())
                .collect()
        } else {
            tab.past
                .ahead()
                .take(WAY)
                .map(|it| it.path.clone())
                .collect()
        };
        let mut lines = Lines::new();
        for (at, path) in way.iter().enumerate() {
            lines.line(self.place_item(path), move |app, _| {
                app.travel(id, back, at + 1);
            });
        }
        let recent = self.saved.recents.iter().filter(|path| !way.contains(path));
        let recent: Vec<PathBuf> = recent.take(RECENT).cloned().collect();
        if !recent.is_empty() && self.settings.tracks_recents() {
            lines.rule().head("Recent");
            for path in recent {
                lines.line(self.place_item(&path), move |app, _| {
                    app.go_or_show(id, path.clone());
                });
            }
        }
        let own = if back {
            Command::Back
        } else {
            Command::Forward
        };
        let key = format!("{id}/{}", own.info().id);
        self.open_menu(lines, Some(Hook::Under(key)), tx);
    }

    /// A line that stands for a place: its name, and the folder it is in.
    fn place_item(&self, path: &std::path::Path) -> Item {
        let above = path.parent().filter(|_| !place::is_drawn(path));
        let above = above.map(|above| self.name_of_path(above));
        Item::act(self.name_of_path(path))
            .signed(Some(self.icon_of_path(path)))
            .noted(above.unwrap_or_default())
    }

    /// Goes to a folder, or shows a file in the folder it is in.
    pub fn go_or_show(&mut self, id: Id, path: PathBuf) {
        let there = path.clone();
        self.later_there(
            id,
            move || there.is_file(),
            move |app, id, is_file| {
                let to = match path.parent().filter(|_| is_file) {
                    Some(folder) => Moment::at(folder.to_path_buf(), path.clone()),
                    None => Moment::new(path),
                };
                app.go(id, to);
            },
        );
    }
}
