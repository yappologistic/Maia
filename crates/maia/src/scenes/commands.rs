//! Menus, the palette, going to a place and the keys of commands.

use maia_config::Command;

use super::{Scene, go};
use crate::app::App;
use crate::options::{Options, Part};
use crate::tab::{Moment, Reach, Step};
use crate::welcome::{Pages, Welcome};

pub(super) const ALL: &[Scene] = &[
    ("cmd-menu", |app| {
        go(app, "Documents");
        app.tab_mut().step(Step::By(3), Reach::One);
        app.soon(|app, tx| app.run(Command::ContextMenu, tx));
    }),
    ("cmd-menu-inner", |app| {
        go(app, "Documents");
        app.tab_mut().step(Step::By(3), Reach::One);
        app.soon(|app, tx| {
            app.run(Command::ContextMenu, tx);
            app.show_inner("Copy As", tx);
        });
    }),
    ("cmd-menu-search", |app| {
        go(app, "Documents");
        app.tab_mut().step(Step::By(3), Reach::One);
        app.soon(|app, tx| {
            app.run(Command::ContextMenu, tx);
            app.search_menu("co");
        });
    }),
    ("cmd-menu-pinned", |app| {
        go(app, "Documents");
        app.tab_mut().step(Step::By(3), Reach::One);
        app.saved.pinned_ctx = ["compress_zip", "copy_path", "properties"]
            .map(str::to_owned)
            .to_vec();
        app.soon(|app, tx| {
            app.run(Command::ContextMenu, tx);
            app.search_menu("");
        });
    }),
    ("cmd-menu-folder", |app| {
        go(app, "Documents");
        app.soon(|app, tx| app.menu_at(None, tx));
    }),
    ("cmd-menu-main", |app| {
        go(app, "Documents");
        app.soon(|app, tx| app.run(Command::MainMenu, tx));
    }),
    ("cmd-menu-quick", |app| {
        go(app, "Documents");
        app.soon(|app, tx| app.run(Command::QuickMenu, tx));
    }),
    ("cmd-menu-view", |app| {
        go(app, "Documents");
        app.soon(|app, tx| {
            let id = app.panels.active();
            app.view_menu(id, tx);
            app.show_inner("Group By", tx);
        });
    }),
    ("cmd-palette", |app| {
        go(app, "Documents");
        app.saved.recent_cmds = vec!["toggle_hidden".into(), "undo".into()];
        app.saved.quick = vec!["duplicate".into()];
        app.saved.aliases.insert("duplicate".into(), "dup".into());
        app.soon(|app, tx| app.run(Command::Palette, tx));
    }),
    ("cmd-palette-found", |app| {
        go(app, "Documents");
        app.soon(|app, tx| {
            app.run(Command::Palette, tx);
            app.find_in_palette("tab");
        });
    }),
    ("cmd-palette-none", |app| {
        go(app, "Documents");
        app.soon(|app, tx| {
            app.run(Command::Palette, tx);
            app.find_in_palette("zzz");
        });
    }),
    ("cmd-palette-dark", |app| {
        app.desktop_is(true);
        go(app, "Documents");
        app.soon(|app, tx| {
            app.run(Command::Palette, tx);
            app.find_in_palette("re");
        });
    }),
    ("cmd-hints", |app| {
        go(app, "Documents");
        app.soon(|app, _| app.soon(|app, tx| app.run(Command::Hints, tx)));
    }),
    ("cmd-hints-dark", |app| {
        app.desktop_is(true);
        app.soon(|app, tx| {
            app.run(Command::MainMenu, tx);
            // Once the menu has come.
            app.soon(|app, _| {
                app.soon(|app, _| app.soon(|app, _| app.soon(|_, tx| App::show_hints(tx))));
            });
        });
    }),
    ("cmd-tabs", |app| {
        go(app, "Documents");
        let (id, home) = (app.panels.active(), app.engines.around.folders.home.clone());
        app.new_tab(id, Moment::new(home.join("Pictures")), true);
        app.new_tab(id, Moment::new(home.join("Music")), true);
        app.soon(|app, tx| {
            app.run(Command::CloseTab, tx);
            app.run(Command::TabSearch, tx);
        });
    }),
    ("cmd-jump", |app| {
        let home = app.engines.around.folders.home.clone();
        for (name, times) in [("Documents", 9), ("Pictures", 4), ("Downloads", 1)] {
            let folder = home.join(name);
            (0..times).for_each(|_| maia_config::visits::note(&mut app.saved.visits, &folder, 0));
        }
        app.soon(|app, tx| app.run(Command::Jump, tx));
    }),
    ("cmd-marks", |app| {
        marks(app);
        app.soon(|app, tx| app.run(Command::GoToMark, tx));
    }),
    ("cmd-marks-set", |app| {
        app.desktop_is(true);
        marks(app);
        app.soon(|app, tx| app.run(Command::SetMark, tx));
    }),
    ("cmd-marks-none", |app| {
        app.soon(|app, tx| app.run(Command::GoToMark, tx));
    }),
    ("cmd-below", |app| {
        go(app, "");
        app.soon(|app, tx| app.run(Command::SubfolderMenu, tx));
    }),
    ("cmd-layouts", |app| {
        for name in ["Photos", "Work"] {
            app.keep_layout(name.into());
        }
        app.soon(|app, tx| app.run(Command::LoadLayout, tx));
    }),
    ("cmd-goto", |app| {
        go(app, "Documents");
        let home = app.engines.around.folders.home.clone();
        app.saved.recents = ["Documents/letter.txt", "Pictures", "Documents/trip.md"]
            .map(|name| home.join(name))
            .to_vec();
        app.soon(|app, tx| app.run(Command::GoTo, tx));
    }),
    ("cmd-goto-path", |app| {
        go(app, "Documents");
        app.soon(|app, tx| {
            app.run(Command::GoTo, tx);
            app.type_place("~/Do");
        });
    }),
    ("cmd-goto-found", |app| {
        app.desktop_is(true);
        app.soon(|app, tx| {
            app.run(Command::GoTo, tx);
            app.type_place("do");
        });
    }),
    ("cmd-goto-none", |app| {
        app.soon(|app, tx| {
            app.run(Command::GoTo, tx);
            app.type_place("qqq");
        });
    }),
    ("cmd-goto-pick", |app| {
        go(app, "Documents");
        app.saved.destinations = vec![app.engines.around.folders.home.join("Pictures")];
        app.soon(|app, _| {
            app.pick_folder(crate::palette::Pick {
                title: "Copy “letter.txt” to".into(),
                yes: "Copy here",
                refuses: std::sync::Arc::new(|_| None),
                then: Box::new(|_, _, _| {}),
            });
            app.type_place("~/Pictures/");
        });
    }),
    ("cmd-keys", |app| {
        go(app, "Documents");
        app.soon(|app, _| {
            let editor = crate::options::keys::KeyEditor::new(app, Command::Back);
            app.show(editor);
        });
    }),
    ("cmd-keys-hear", |app| {
        go(app, "Documents");
        app.soon(|app, _| {
            let editor = crate::options::keys::KeyEditor::hearing(app, Command::Back);
            app.show(editor);
        });
    }),
    ("cmd-menu-dark", |app| {
        app.desktop_is(true);
        go(app, "Documents");
        app.tab_mut().step(Step::By(3), Reach::One);
        app.saved.pinned_ctx = vec!["compress_zip".into(), "tag:Red".into()];
        app.soon(|app, tx| {
            app.run(Command::ContextMenu, tx);
            app.show_inner("Tags", tx);
        });
    }),
    ("cmd-options", |app| options(app, Part::Look)),
    ("cmd-options-files", |app| options(app, Part::Files)),
    ("cmd-options-hands", |app| options(app, Part::Hands)),
    ("cmd-options-preview", |app| options(app, Part::Preview)),
    ("cmd-options-search", |app| options(app, Part::Search)),
    ("cmd-options-git", |app| options(app, Part::Git)),
    ("cmd-options-system", |app| options(app, Part::System)),
    ("cmd-options-keys", |app| options(app, Part::Keys)),
    ("cmd-options-dark", |app| {
        app.desktop_is(true);
        app.settings.folder_sizes = false;
        app.settings.spacing = 1.2;
        options(app, Part::Files);
    }),
    ("cmd-options-found", |app| {
        app.settings.font_size = 12.5;
        app.soon(|app, _| {
            let options = Options::finding(app, "size");
            app.show(options);
        });
    }),
    ("cmd-options-none", |app| {
        app.soon(|app, _| {
            let options = Options::finding(app, "qqqq");
            app.show(options);
        });
    }),
    ("cmd-themes", |app| {
        go(app, "Documents");
        app.soon(|app, tx| app.run(Command::ChooseTheme, tx));
    }),
    ("cmd-themes-dark", |app| {
        app.desktop_is(true);
        go(app, "Documents");
        app.soon(|app, tx| app.run(Command::ChooseTheme, tx));
    }),
    ("cmd-actions", |app| {
        app.settings
            .custom_actions
            .push(maia_config::settings::CustomAction {
                name: "Edit in GIMP".into(),
                command: "gimp %F".into(),
                extensions: "png, jpg, xcf".into(),
                ..Default::default()
            });
        app.soon(|app, tx| app.run(Command::CustomActions, tx));
    }),
    ("cmd-actions-none", |app| {
        app.desktop_is(true);
        app.settings.custom_actions.clear();
        app.soon(|app, tx| app.run(Command::CustomActions, tx));
    }),
    ("cmd-tour", |app| tour(app, Pages::Tour, 0, 0)),
    ("cmd-tour-look", |app| tour(app, Pages::Tour, 1, 0)),
    ("cmd-tour-size", |app| tour(app, Pages::Tour, 2, 0)),
    ("cmd-tour-clicks", |app| {
        app.settings.single_click = true;
        tour(app, Pages::Tour, 3, 2);
    }),
    ("cmd-tour-seen", |app| tour(app, Pages::Tour, 4, 0)),
    ("cmd-tour-extras", |app| tour(app, Pages::Tour, 5, 0)),
    ("cmd-tour-goto", |app| tour(app, Pages::Tour, 6, 3)),
    ("cmd-tour-palette", |app| tour(app, Pages::Tour, 7, 3)),
    ("cmd-tour-beside", |app| tour(app, Pages::Tour, 8, 2)),
    ("cmd-tour-inside", |app| tour(app, Pages::Tour, 9, 1)),
    ("cmd-tour-git", |app| tour(app, Pages::Tour, 10, 0)),
    ("cmd-tour-arrived", |app| tour(app, Pages::Tour, 6, 4)),
    ("cmd-tour-packed", |app| tour(app, Pages::Tour, 7, 4)),
    ("cmd-tour-code", |app| tour(app, Pages::Tour, 9, 3)),
    ("cmd-tour-history", |app| tour(app, Pages::Tour, 10, 1)),
    ("cmd-tour-first-dark", |app| {
        app.desktop_is(true);
        tour(app, Pages::Tour, 0, 0);
    }),
    ("cmd-tour-dark", |app| {
        app.desktop_is(true);
        tour(app, Pages::Tour, 2, 0);
    }),
    ("cmd-news", |app| {
        app.desktop_is(true);
        tour(app, Pages::News, 1, 2);
    }),
    ("cmd-news-first", |app| tour(app, Pages::News, 0, 0)),
    ("cmd-news-also", |app| tour(app, Pages::News, 3, 0)),
    ("cmd-about", |app| {
        app.soon(|app, tx| app.run(Command::About, tx));
    }),
    ("cmd-chord", |app| {
        let own = ("properties".to_owned(), vec!["Ctrl+K, P".to_owned()]);
        app.settings.hotkeys = [own].into();
        app.keep_settings();
        app.soon(|app, tx| {
            let keys = app.keymap.first(Command::Properties).cloned();
            if let Some(key) = keys.and_then(|keys| keys.first().copied()) {
                app.input.pressed.press(&app.keymap, key, tx.clock());
            }
        });
    }),
    ("cmd-view", |app| {
        app.soon(|app, tx| app.run(Command::SavedView, tx));
    }),
    ("cmd-notices", notices),
    ("cmd-notice-update", |app| {
        app.notices
            .offer_uncalled("Maia 9.9.9 is out", "Update", Command::UpdateMaia);
    }),
    ("cmd-notices-dark", |app| {
        app.desktop_is(true);
        notices(app);
    }),
    ("cmd-dock", |app| {
        let frame = app.frame((1180.0, 760.0));
        if let Some((_, rect)) = frame.panels.first() {
            app.show_docking(*rect);
        }
    }),
];

fn marks(app: &mut App) {
    let home = app.engines.around.folders.home.clone();
    let marks = [("d", "Documents"), ("m", "Music"), ("x", "Old/plans")];
    let marks = marks.map(|(key, name)| (key.to_owned(), home.join(name)));
    app.saved.marks.extend(marks);
}

fn options(app: &mut App, part: Part) {
    go(app, "Documents");
    app.options_part = part;
    app.soon(|app, tx| app.run(Command::Options, tx));
}

/// The page `at` of `pages`, at the act `act` of its film.
fn tour(app: &mut App, pages: Pages, at: usize, act: usize) {
    app.look_at_mark();
    app.look_at_setup();
    app.soon(move |app, _| app.show(Welcome::at(pages, at, act)));
}

/// One of each kind of thing that is said at the foot.
fn notices(app: &mut App) {
    app.notices.complain(
        "Couldn't mount the drive: wrong fs type, bad option, bad superblock on /dev/sdb1, missing \
         codepage or helper program, or other error",
    );
    app.notices.done("Copied the path");
    app.notices
        .done_with("Moved 3 items to the trash", "Undo", Command::Undo);
}
