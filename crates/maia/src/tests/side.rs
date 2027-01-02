//! The sidebar: what is typed over it, bookmarks that move, and where its rows lead.

use maia_base::can;
use maia_base::words::BIN;
use maia_config::Command;
use maia_desktop::appearance::Scheme;
use rune::PointerButton;

use super::Stage;
use crate::scenes::manner::put_on_mac;
use crate::sidebar::parts::{Goal, parts};
use crate::sidebar::{Mark, Place};

/// A window with folders, two of them and a missing one bookmarked.
fn stage() -> Stage {
    let mut stage = Stage::new(&["Music/a.ogg", "Work/plan.txt", "Letters/", "note.txt"]);
    let marks = ["Work", "Letters", "gone"].map(|name| stage.path(name));
    stage.app().saved.bookmarks = marks.to_vec();
    stage.rest();
    stage
}

fn mark(stage: &Stage, name: &str) -> String {
    format!("mark/{}", stage.path(name).display())
}

/// The rows of the bookmarks, from the top.
fn marks(stage: &mut Stage) -> Vec<String> {
    let marks = stage.app().saved.bookmarks.clone();
    marks
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn letters_over_the_sidebar_narrow_it_down() {
    let mut stage = stage();
    let work = mark(&stage, "Work");
    stage.hover(&work, 0.1);
    stage.press("l");
    stage.press("e");
    stage.press("t");
    assert_eq!(stage.app().sidebar.sieve(), Some("let"));
    assert!(stage.app().tab().filter.text.is_empty(), "not the list");
    let letters = mark(&stage, "Letters");
    assert!(stage.window.find(&letters).is_some());
    assert!(stage.window.find(&work).is_none());
    // Return goes to the first one, and the field is gone.
    stage.press("enter");
    assert_eq!(stage.window.state.tab().path, stage.path("Letters"));
    assert!(stage.app().sidebar.filter.is_none());
    // Over the list, letters are for the list.
    stage.window.pointer_move(700.0, 500.0);
    stage.rest();
    stage.press("w");
    assert!(stage.app().sidebar.filter.is_none());
    assert_eq!(stage.app().tab().filter.text, "w");
}

#[test]
fn the_command_shows_the_sidebar_and_its_filter() {
    let mut stage = stage();
    stage.app().sidebar.open = false;
    stage.app().saved.sidebar_collapsed = vec!["bookmarks".into()];
    stage.run(Command::FilterSidebar);
    assert!(stage.app().sidebar.open);
    let work = mark(&stage, "Work");
    assert!(stage.window.find(&work).is_none(), "folded");
    for letter in ["w", "o", "r"] {
        stage.press(letter);
    }
    assert!(stage.window.find(&work).is_some(), "found all the same");
    for letter in ["x", "x"] {
        stage.press(letter);
    }
    assert!(stage.shows("Nothing here has that name"));
    stage.press("escape");
    assert!(stage.app().sidebar.filter.is_none());
    assert!(stage.app().sidebar.open);
}

#[test]
fn bookmarks_are_drawn_to_another_place() {
    let mut stage = stage();
    assert_eq!(marks(&mut stage), ["Work", "Letters", "gone"]);
    let (work, letters) = (mark(&stage, "Work"), mark(&stage, "Letters"));
    let (from, to) = (stage.at(&work), stage.at(&letters));
    let to = (to.0, to.1 + 12.0);
    stage.window.pointer_move(from.0, from.1);
    stage.window.pointer_down(from.0, from.1);
    stage.window.frame(super::FRAME);
    stage.window.pointer_move(to.0, to.1);
    stage.window.frame(super::FRAME);
    let moving = stage.app().sidebar.moving.unwrap();
    assert_eq!((moving.from, moving.to), (0, 2));
    stage.window.pointer_up(to.0, to.1);
    stage.rest();
    assert_eq!(marks(&mut stage), ["Letters", "Work", "gone"]);
    assert_eq!(
        stage.window.state.tab().path,
        stage.path(""),
        "and nothing opened"
    );
    // The menu does it for the keyboard.
    stage.right_click(&work);
    stage.press_words("Move Down");
    assert_eq!(marks(&mut stage), ["Letters", "gone", "Work"]);
    stage.right_click(&work);
    stage.press_words("Remove Bookmark");
    assert_eq!(marks(&mut stage), ["Letters", "gone"]);
}

#[test]
fn a_bookmark_that_is_gone_says_so_until_it_is_back() {
    let mut stage = stage();
    let gone = stage.path("gone");
    assert_eq!(stage.app().sidebar.mark(&gone), Mark::Gone);
    if !maia_testkit::link(stage.path("Music"), &gone) {
        return;
    }
    let note = stage.path("note.txt");
    stage.app().saved.bookmarks.push(note.clone());
    stage.rest();
    assert_eq!(stage.app().sidebar.mark(&gone), Mark::Link);
    assert_eq!(stage.app().sidebar.mark(&note), Mark::File);
    // A file that is a bookmark is shown in its folder.
    let key = mark(&stage, "note.txt");
    stage.app().tab_mut().choice.clear();
    stage.click(&key);
    assert_eq!(stage.chosen(), ["note.txt"]);
}

#[test]
fn recent_folders_are_the_last_ones_gone_to() {
    let mut stage = stage();
    std::fs::create_dir(stage.path("Diary")).unwrap();
    stage.put("Diary/monday.txt", b"");
    stage.app().saved.sidebar_collapsed.clear();
    let now = maia_base::time::now().cast_unsigned();
    for (name, ago) in [("Work", 50), ("Music", 30), ("Diary", 20), ("never", 10)] {
        let path = stage.path(name);
        let visits = &mut stage.app().saved.visits;
        maia_config::visits::note(visits, &path, now + 100 - ago);
    }
    stage.app().sidebar.has_gone = true;
    stage.rest();
    let recent = stage.app().sidebar.recent.clone();
    let last = ["Diary", "Music", "Work"].map(|name| stage.path(name));
    assert_eq!(recent[..3], last);
    // Places and bookmarks stand above already.
    let row = |stage: &Stage, name: &str| format!("recent/{}", stage.path(name).display());
    let rows = ["Diary", "Music", "Work"].map(|name| stage.count(&row(&stage, name)));
    assert_eq!(rows, [1, 0, 0]);
    stage.click(&row(&stage, "Diary"));
    assert_eq!(stage.names(), ["monday.txt"]);
    let ground = stage.app().look.colors.press;
    let rows = stage.window.elements().into_iter();
    let lit = rows.filter(|el| el.role == "link" && el.fill == ground);
    assert_eq!(lit.count(), 1);
}

#[test]
fn a_row_opens_in_a_tab_or_beside() {
    let mut stage = stage();
    let work = mark(&stage, "Work");
    stage.app().settings.middle_click = maia_config::settings::MiddleClick::OpenInNewTab;
    stage.press_with(&work, PointerButton::Middle);
    let tabs = |stage: &mut Stage| stage.app().panels.now().tabs().len();
    assert_eq!(tabs(&mut stage), 2);
    assert_eq!(stage.window.state.tab().path, stage.path(""), "behind");
    stage.hold("ctrl");
    stage.click(&work);
    stage.hold("");
    assert_eq!(tabs(&mut stage), 3);
    assert_eq!(stage.window.state.tab().path, stage.path("Work"));
    stage.right_click(&work);
    stage.press_words("Open to the Right");
    assert_eq!(stage.app().panels.iter().count(), 2);
    stage.right_click(&work);
    stage.press_words("Properties");
    stage.sees("inode/directory");
    assert_eq!(stage.labels("dialog"), ["Work"]);
}

#[test]
fn the_trash_is_one_step_with_its_own_name() {
    let mut stage = stage();
    if !can::TRASH {
        let front = stage.app().engines.around.bin.front();
        assert!(stage.app().is_shown_by_system(&front));
        return;
    }
    let id = stage.app().panels.active();
    let go = |stage: &mut Stage, path: std::path::PathBuf| {
        stage.app().go(id, crate::tab::Moment::new(path));
        stage.rest();
    };
    let title = |stage: &mut Stage| stage.window.state.title_of(stage.window.state.tab());
    let bin = stage.app().engines.around.bin.clone();
    // Where the trash is no folder of its own, what is in it lies elsewhere under other names.
    if bin.is_gathered(&bin.front()) {
        go(&mut stage, bin.front());
        assert_eq!(title(&mut stage), BIN);
        assert_eq!(crumbs(&stage), [BIN]);
        // Its path is a word of the system. Nobody gets to see it.
        assert_eq!(stage.app().short(&bin.front()), BIN);
        stage.run(Command::CopyPathRaw);
        assert_eq!(stage.copied(), BIN);
        for compact in [false, true] {
            stage.app().settings.compact_paths = compact;
            stage.rest();
            assert!(!stage.shows(&bin.front().display().to_string()));
        }
        stage.run(Command::AddressBar);
        assert!(!stage.shows(&bin.front().display().to_string()));
        stage.press("escape");
        stage.run(Command::Up);
        assert_eq!(title(&mut stage), "Computer");
        return;
    }
    let trash = stage.folder.path().join("trash/files");
    std::fs::create_dir_all(trash.join("old/deep")).unwrap();
    go(&mut stage, trash.clone());
    assert_eq!(title(&mut stage), "Trash");
    assert_eq!(crumbs(&stage), ["Trash"]);
    go(&mut stage, trash.join("old/deep"));
    assert_eq!(crumbs(&stage), ["Trash", "old", "deep"]);
    assert_eq!(title(&mut stage), "deep");
    assert!(stage.shows("This folder is empty") && !stage.shows("new folder"));
    let stick = stage.path("stick/.Trash-1000/files");
    std::fs::create_dir_all(&stick).unwrap();
    go(&mut stage, stick);
    assert!(stage.shows("Trash is empty") && !stage.shows("paste here"));
    assert_eq!(title(&mut stage), "Trash");
    assert_eq!(crumbs(&stage), ["Trash"]);
    stage.run(Command::Up);
    assert_eq!(title(&mut stage), "Computer");
}

/// The steps of the path that are shown.
fn crumbs(stage: &Stage) -> Vec<String> {
    let steps = stage.window.elements().into_iter().filter(|el| {
        let key = el.key.as_deref().unwrap_or_default();
        !el.exiting && key.starts_with("crumb/")
    });
    let labels = steps.filter_map(|el| el.label);
    labels
        .map(|label| label.trim_start_matches("Go to ").to_owned())
        .collect()
}

#[test]
fn the_last_folder_of_a_path_is_worth_more_than_an_empty_field() {
    for (wide, has_field) in [(1100.0, true), (740.0, false)] {
        let mut stage = Stage::sized((wide, 600.0), &["Projects/Photographs from Norway/a"]);
        let id = stage.app().panels.active();
        let deep = stage.path("Projects/Photographs from Norway");
        stage.app().go(id, crate::tab::Moment::new(deep));
        stage.rest();
        let field = stage.window.find(&crate::chrome::filter_key(id));
        assert_eq!(field.is_some(), has_field, "{wide}");
        assert_eq!(crumbs(&stage).last().unwrap(), "Photographs from Norway");
    }
}

#[test]
fn the_folder_one_is_in_is_said_whole_before_those_above_it() {
    let above = "OWMGDVXNZH.WOMAQMWG";
    let last = "Garden";
    let folder = format!("{above}/{last}/a.txt");
    let wide_of = |window: f32| {
        let mut stage = Stage::sized((window, 600.0), &[&folder]);
        stage.go(&format!("{above}/{last}"));
        assert_eq!(crumbs(&stage).last().unwrap(), last);
        let step = stage.path(&format!("{above}/{last}"));
        stage.rect(&format!("crumb/{}", step.display()))[2]
    };
    let whole = wide_of(1600.0);
    for window in (700..1200).step_by(20) {
        let wide = wide_of(window as f32);
        assert!(wide > whole - 0.5, "{wide} of {whole} at {window}");
    }
}

#[test]
fn the_wheel_opens_places_behind_whatever_it_does_to_items() {
    let mut stage = stage();
    stage.app().settings.middle_click = maia_config::settings::MiddleClick::OpenInSplit;
    let work = mark(&stage, "Work");
    let paths = |stage: &mut Stage| -> Vec<std::path::PathBuf> {
        let tabs = stage.app().panels.now().tabs().iter();
        tabs.map(|tab| tab.path.clone()).collect()
    };
    let home = stage.path("");
    stage.press_with(&work, PointerButton::Middle);
    assert_eq!(paths(&mut stage), [home.clone(), stage.path("Work")]);
    assert_eq!(stage.app().tab().path, home);
    stage
        .app()
        .go_to_goal(&Goal::Timeline, crate::sidebar::parts::Open::Aside);
    stage.rest();
    let app = stage.app();
    assert_eq!((app.panels.count(), app.panels.now().tabs().len()), (1, 3));
    assert_eq!(app.panels.now().front(), 0);
    assert!(app.tab().smart.is_none());
    assert!(
        app.panels
            .now()
            .tabs()
            .iter()
            .any(|tab| tab.smart.is_some())
    );

    stage.go("Work");
    let step = format!("crumb/{}", stage.folder.path().join("home").display());
    stage.press_with(&step, PointerButton::Middle);
    assert_eq!(stage.app().panels.count(), 1);
    assert_eq!(stage.window.state.tab().path, stage.path("Work"));
    assert_eq!(paths(&mut stage).len(), 4);
}

#[test]
fn a_menu_of_something_else_leaves_the_sidebar_alone() {
    let mut stage = stage();
    let work = mark(&stage, "Work");
    let row = |stage: &Stage| {
        let popup = stage.window.state.over.popup.as_ref();
        popup.expect("a menu is open").row.clone()
    };
    stage.right_click(&work);
    assert_eq!(row(&stage).as_ref(), Some(&work));
    stage.press("escape");
    stage.run(Command::MainMenu);
    assert_eq!(row(&stage), None);
}

/// Where every row leads, from the top, with what it is called.
fn rows(stage: &mut Stage) -> Vec<(&'static str, Vec<(String, Goal)>)> {
    let parts = parts(stage.app()).into_iter();
    let named = |part: crate::sidebar::parts::Part<'_>| {
        let spots = part.spots.into_iter();
        (
            part.name,
            spots.map(|spot| (spot.name, spot.goal)).collect(),
        )
    };
    parts.map(named).collect()
}

/// The style of macOS has the order and the names of Finder, and every place that the others have:
/// none is lost and none stands there twice.
#[test]
fn the_style_of_macos_has_the_same_places_in_the_order_of_finder() {
    let mut stage = stage();
    stage.app().sidebar.beside = vec![Place {
        name: "Applications".into(),
        path: "/Applications".into(),
        icon: &maia_ui::icons::APPLICATIONS,
    }];
    let all = |rows: Vec<(&'static str, Vec<(String, Goal)>)>| -> Vec<Goal> {
        let rows = rows.into_iter().flat_map(|(_, rows)| rows);
        rows.map(|(_, goal)| goal).collect()
    };
    let usual = all(rows(&mut stage));
    assert!(!usual.contains(&Goal::Path("/Applications".into())));
    put_on_mac(stage.app(), Scheme::Light, false);
    let named = rows(&mut stage);
    let heads: Vec<_> = named.iter().map(|(name, _)| *name).collect();
    assert_eq!(heads[..3], ["", "Favorites", "Locations"]);
    let names =
        |at: usize| -> Vec<&str> { named[at].1.iter().map(|(name, _)| name.as_str()).collect() };
    assert_eq!(names(0), ["Recents"]);
    assert_eq!(names(1)[0], "Applications");
    assert!(names(1).ends_with(&["Work", "Letters", "gone"]));
    let home = stage.app().engines.around.folders.home.clone();
    let own = home.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(names(2)[0], own);
    assert_eq!(names(2).last(), Some(&BIN));
    let mac = all(named.clone());
    for goal in &usual {
        let count = |of: &[Goal]| of.iter().filter(|it| *it == goal).count();
        assert_eq!(count(&mac), count(&usual), "{goal:?}");
    }
    assert_eq!(mac.len(), usual.len() + 1);
}
