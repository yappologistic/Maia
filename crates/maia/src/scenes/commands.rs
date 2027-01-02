//! Menus, the palette, going to a place and the keys of commands.

use std::rc::Rc;

use maia_config::{Command, Settings};

use super::{Scene, go};
use crate::app::App;
use crate::options::{Options, Part};
use crate::tab::{Moment, Reach, Step};
use crate::welcome::{Step as TourStep, Tour, VERSIONS, WhatsNew};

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
    ("cmd-tour", |app| tour(app, TourStep::Welcome)),
    ("cmd-tour-dark", |app| {
        app.desktop_is(true);
        tour(app, TourStep::Welcome);
    }),
    ("cmd-tour-look", |app| tour(app, TourStep::Look)),
    ("cmd-tour-look-dark", |app| {
        app.desktop_is(true);
        tour(app, TourStep::Look);
    }),
    ("cmd-tour-large", |app| {
        set(app, |to| (to.font_size, to.spacing) = (16.0, 1.25));
        tour(app, TourStep::Look);
    }),
    ("cmd-tour-behave", |app| tour(app, TourStep::Behave)),
    ("cmd-tour-behave-one", |app| {
        set(app, |to| (to.single_click, to.show_hidden) = (true, true));
        tour(app, TourStep::Behave);
    }),
    ("cmd-tour-try", |app| tour(app, TourStep::Try)),
    ("cmd-tour-try-goto", |app| {
        tried(app, &[Command::GoTo], "ho");
    }),
    ("cmd-tour-try-palette", |app| {
        tried(app, &[Command::ToggleInspector, Command::Palette], "");
    }),
    ("cmd-tour-try-none", |app| {
        tried(app, &[Command::GoTo], "qq");
    }),
    ("cmd-tour-try-beside", |app| {
        tried(app, &[Command::SplitRight, Command::CopyToOther], "");
    }),
    ("cmd-tour-try-shown", |app| {
        tour(app, TourStep::Try);
        app.soon(|app, _| {
            app.in_dialog(|it: &mut Tour, _| it.show_how(3));
        });
    }),
    ("cmd-tour-try-done", |app| {
        set(app, |to| to.animations = false);
        tour(app, TourStep::Try);
        app.soon(|app, _| {
            app.in_dialog(|it: &mut Tour, _| it.all_done());
        });
    }),
    ("cmd-tour-ready", |app| tour(app, TourStep::Ready)),
    ("cmd-tour-ready-menu", |app| more(app, 1)),
    ("cmd-tour-ready-tabs", |app| {
        app.desktop_is(true);
        more(app, 2);
    }),
    ("cmd-tour-ready-undo", |app| more(app, 3)),
    ("cmd-news", |app| news(app, 0)),
    ("cmd-news-dark", |app| {
        app.desktop_is(true);
        news(app, 0);
    }),
    ("cmd-news-088", |app| news_of(app, "0.8.8")),
    ("cmd-news-087", |app| news_of(app, "0.8.7")),
    ("cmd-news-086", |app| news_of(app, "0.8.6")),
    ("cmd-news-085", |app| news_of(app, "0.8.5")),
    ("cmd-news-084", |app| news_of(app, "0.8.4")),
    ("cmd-news-083", |app| news_of(app, "0.8.3")),
    ("cmd-news-082", |app| news_of(app, "0.8.2")),
    ("cmd-news-081", |app| news_of(app, "0.8.1")),
    ("cmd-news-080", |app| news_of(app, "0.8.0")),
    ("cmd-notice-updated", |app| app.say_updated("0.8.7")),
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

/// Changes settings for this picture alone: they are not written down.
fn set(app: &mut App, change: impl FnOnce(&mut Settings)) {
    change(&mut app.settings);
    app.look = Rc::new(app.dressed(app.theme()));
}

/// The tour at `step`.
fn tour(app: &mut App, step: TourStep) {
    app.look_at_mark();
    app.look_at_setup();
    app.soon(move |app, tx| {
        let tour = Tour::at(step, app);
        app.show(tour);
        tx.focus_when_shown(step.first(), false);
    });
}

/// Its last step, with one of the things more to find.
fn more(app: &mut App, at: usize) {
    app.look_at_setup();
    app.soon(move |app, _| {
        let tour = Tour::at_more(at, app);
        app.show(tour);
    });
}

/// The step to try things in, after these commands and with this typed.
fn tried(app: &mut App, commands: &'static [Command], typed: &'static str) {
    // A check that draws itself is not there at first.
    set(app, |to| to.animations = false);
    tour(app, TourStep::Try);
    app.soon(move |app, _| {
        app.in_dialog(|it: &mut Tour, _| it.tried(commands, typed));
    });
}

fn news(app: &mut App, at: usize) {
    app.look_at_mark();
    app.soon(move |app, _| app.show(WhatsNew::at(at)));
}

/// What is told of the version with this `number`.
fn news_of(app: &mut App, number: &str) {
    let at = VERSIONS.iter().position(|version| version.number == number);
    news(app, at.unwrap_or_default());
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
