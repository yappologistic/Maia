//! The menu of a folder, and how it is shown: the view, the order and the groups.

use maia_config::Command;
use maia_config::commands::GROUPINGS;
use maia_fs::look::{Column, GroupBy};
use maia_ui::{Item, icons};
use rune::Tx;

use super::Where;
use crate::app::App;
use crate::palette::sign;
use crate::panels::Id;
use crate::place;
use crate::popup::Lines;

/// Ways to show a folder, and what a menu calls them where it has said that they are that.
const VIEWS: [(Command, &str); 8] = [
    (Command::ViewDetails, "Details"),
    (Command::ViewTree, "Tree"),
    (Command::ViewList, "List"),
    (Command::ViewMedium, "Medium Icons"),
    (Command::ViewLarge, "Large Icons"),
    (Command::ViewXL, "Extra Large Icons"),
    (Command::ViewColumns, "Columns"),
    (Command::ViewStack, "Stack"),
];

const ORDERS: [(Command, &str); 10] = [
    (Command::SortName, "Name"),
    (Command::SortSize, "Size"),
    (Command::SortModified, "Date Modified"),
    (Command::SortCreated, "Date Created"),
    (Command::SortType, "Type"),
    (Command::SortTags, "Tag"),
    (Command::SortTaken, "Date Taken"),
    (Command::SortDimensions, "Dimensions"),
    (Command::SortDuration, "Duration"),
    (Command::SortColour, "Colour"),
];

impl App {
    /// The menu of the folder that is shown.
    pub(super) fn folder_lines(&self) -> Lines {
        let mut lines = Lines::new().pinnable();
        let place = self.place();
        match place {
            Where::Trash => {
                lines.offer_all(self, &[Command::EmptyTrash]);
            }
            Where::Computer | Where::Page => {}
            Where::Folder | Where::Archive => {
                lines.offer_all(
                    self,
                    &[
                        Command::NewFolder,
                        Command::NewFile,
                        Command::Paste,
                        Command::PasteEarlier,
                        Command::ShelfMoveHere,
                        Command::ShelfCopyHere,
                    ],
                );
                let whole = match place {
                    Where::Archive => Command::ExtractHere,
                    _ => Command::OpenTerminal,
                };
                lines.rule().offer_all(self, &[whole]);
                self.own_actions(&mut lines, true);
            }
        }
        lines
            .rule()
            .offer_all(self, &[Command::SelectAll])
            .more("Show As", Some(&icons::LAYOUT_GRID), self.show_as())
            .more("Order By", Some(&icons::ARROW_DOWN_A_Z), self.orders())
            .more("Group By", Some(&icons::GROUP), self.groups())
            .named(
                self,
                Command::ToggleHidden,
                Some(&icons::EYE),
                "Hidden Files",
            )
            .offer_all(self, &[Command::SavedView, Command::Refresh])
            .rule();
        match place {
            Where::Computer => {
                lines.offer_all(self, &[Command::ConnectServer]);
            }
            Where::Folder => {
                // In a project alone: elsewhere there is no code to search.
                if self.tab().status().is_some() {
                    lines.offer_all(self, &[Command::CodeSearch]);
                }
                lines
                    .offer_all(
                        self,
                        &[
                            Command::SaveSmart,
                            Command::FindDuplicates,
                            Command::SpaceUsed,
                            Command::TidyFolder,
                        ],
                    )
                    .rule();
                if !place::is_drawn(&self.tab().path) {
                    lines.known(
                        Command::ToggleBookmark.info().id,
                        self.bookmark_item(),
                        |app, tx| app.run(Command::ToggleBookmark, tx),
                    );
                }
            }
            _ => {}
        }
        if self.tab().is_real() {
            lines.offer_all(self, &[Command::Properties]);
        }
        lines
    }

    /// The line that adds what is chosen, or this folder, to the bookmarks or takes it away.
    pub(super) fn bookmark_item(&self) -> Item {
        let name = if self.is_on(Command::ToggleBookmark) == Some(true) {
            "Remove Bookmark"
        } else {
            "Add Bookmark"
        };
        Item::act(name)
            .signed(&icons::BOOKMARK)
            .keyed(crate::keys::caps(&self.keymap, Command::ToggleBookmark))
    }

    pub(super) fn views(&self) -> Lines {
        let mut lines = Lines::new();
        for (command, name) in VIEWS {
            lines.named(self, command, Some(sign(command)), name);
        }
        lines
    }

    /// The same, with what is listed of the folder below.
    pub(super) fn show_as(&self) -> Lines {
        let mut lines = self.views();
        lines.rule();
        if self.can(Command::ToggleFlatten) {
            lines.named(
                self,
                Command::ToggleFlatten,
                Some(&icons::FOLDER_TREE),
                self.name_of_all(),
            );
        }
        lines
    }

    /// What it is called to list everything below: in a tree the folders open where they are.
    fn name_of_all(&self) -> &'static str {
        if self.tab().is_tree() {
            "Open Everything Below"
        } else {
            "What Is in Folders Too"
        }
    }

    pub(super) fn orders(&self) -> Lines {
        let mut lines = Lines::new();
        for (command, name) in ORDERS {
            if self.can(command) {
                lines.named(self, command, None, name);
            }
        }
        let down = self.tab().settings.desc;
        lines
            .rule()
            .line(Item::act("Ascending").turned(!down), |app, _| {
                app.turn_order(false);
            })
            .line(Item::act("Descending").turned(down), |app, _| {
                app.turn_order(true);
            })
            .rule()
            .named(self, Command::ToggleFoldersFirst, None, "Folders First")
            .named(self, Command::ToggleRecentsOnTop, None, "Recent on Top");
        lines
    }

    pub(super) fn groups(&self) -> Lines {
        let mut lines = Lines::new();
        for command in GROUPINGS {
            if !self.can(command) {
                continue;
            }
            let title = command.info().title;
            let name = title.strip_prefix("Group By ").unwrap_or("None");
            lines.named(self, command, None, name);
            if command == Command::GroupNone {
                lines.rule();
            }
        }
        lines
            .rule()
            .offer_all(self, &[Command::GroupExpandAll, Command::GroupCollapseAll]);
        lines
    }

    fn turn_order(&mut self, down: bool) {
        let tab = self.tab_mut();
        let key = tab.settings.sort;
        tab.sort_by(key, Some(down));
    }

    /// The menu of ways to show the folder.
    pub fn view_lines(&self) -> Lines {
        let mut lines = self.views().sized();
        let grouped = self.tab().settings.group != GroupBy::None;
        let group = if grouped { "Grouped By" } else { "Group By" };
        lines
            .rule()
            .more("Order By", Some(&icons::ARROW_DOWN_A_Z), self.orders())
            .more(group, Some(&icons::GROUP), self.groups())
            .rule()
            .named(
                self,
                Command::ToggleFlatten,
                Some(&icons::FOLDER_TREE),
                self.name_of_all(),
            )
            .named(
                self,
                Command::ToggleHidden,
                Some(&icons::EYE),
                "Hidden Files",
            )
            .offer(self, Command::OnlyChanged, Some(sign(Command::OnlyChanged)))
            .rule()
            .command(self, Command::SavedView, Some(&icons::SAVE));
        lines
    }

    /// Which columns there are, from a title of the list.
    pub fn columns_menu(&mut self, panel: Id, tx: &mut Tx) {
        let Some(tab) = self.tab_of(panel) else {
            return;
        };
        let columns = &tab.settings.columns;
        let shown = |column| columns.iter().any(|(known, _)| *known == column);
        let mut lines = Lines::new();
        lines.head("Columns");
        for column in Column::ALL {
            if column == Column::Name {
                continue;
            }
            let item = Item::act(column.title()).turned(shown(column));
            lines.line(item, move |app, _| {
                if let Some(tab) = app.tab_of_mut(panel) {
                    tab.toggle_column(column);
                }
            });
        }
        self.open_menu(lines, None, tx);
    }

    /// The menu of the heading of a group.
    pub fn group_menu(&mut self, panel: Id, label: String, tx: &mut Tx) {
        self.panels.focus(panel);
        let groups = &self.tab().view.groups;
        let closed = groups
            .iter()
            .any(|group| group.label == label && group.closed);
        let mut lines = Lines::new();
        let item = Item::act(if closed {
            "Expand Group"
        } else {
            "Collapse Group"
        });
        lines
            .line(item, move |app, _| {
                if let Some(tab) = app.tab_of_mut(panel) {
                    tab.fold_group(&label);
                }
            })
            .rule()
            .command(self, Command::GroupExpandAll, None)
            .command(self, Command::GroupCollapseAll, None)
            .rule()
            .more("Group By", None, self.groups());
        self.open_menu(lines, None, tx);
    }
}
