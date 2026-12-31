//! What is found by typing besides commands and places: tabs, used folders, marks, layouts and
//! what is in a folder of the path.

use std::path::PathBuf;

use maia_config::Command;

use super::{FRAME, Stage};

#[test]
fn a_tab_is_found_by_its_name_or_its_folder() {
    let mut stage = Stage::new(&["One/deep/", "Two/"]);
    let (deep, two) = (stage.path("One/deep"), stage.path("Two"));
    stage.window.update(move |app, _| {
        let id = app.panels.active();
        app.new_tab(id, crate::tab::Moment::new(deep), true);
        app.new_tab(id, crate::tab::Moment::new(two), true);
    });
    stage.rest();
    stage.press("ctrl shift e");
    assert_eq!(stage.labels("option").len(), 3);
    stage.write("one");
    let first = format!("deep, {}", stage.short("One"));
    assert_eq!(stage.labels("option").first(), Some(&first));
    stage.press("enter");
    let deep = stage.path("One/deep");
    assert_eq!(stage.app().tab().path, deep);
    stage.press("ctrl w");
    stage.press("ctrl shift e");
    assert!(stage.shows("Closed lately"));
    stage.write("deep");
    stage.press("enter");
    assert_eq!(stage.app().tab().path, deep, "it is open again");
    assert!(stage.app().closed.is_empty());
}

#[test]
fn jump_offers_the_most_used_folder_first() {
    let mut stage = Stage::new(&["Often/", "Once/", "Gone/"]);
    let (often, once, gone) = (stage.path("Often"), stage.path("Once"), stage.path("Gone"));
    std::fs::remove_dir(&gone).unwrap();
    for (path, times) in [(&often, 5), (&once, 1), (&gone, 9)] {
        let visits = &mut stage.app().saved.visits;
        (0..times).for_each(|_| maia_config::visits::note(visits, path, 0));
    }
    stage.press("ctrl g");
    // They are looked for on a thread of their own.
    let mut rows = Vec::new();
    for _ in 0..500 {
        stage.rest();
        rows = stage.labels("option");
        if rows.len() > 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    assert_eq!(
        rows.len(),
        2,
        "the folder that is gone is not offered: {rows:?}"
    );
    assert!(rows.first().unwrap().ends_with("Often"));
    stage.write("onc");
    stage.press("enter");
    assert_eq!(stage.app().tab().path, once);
}

#[test]
fn the_tab_that_fits_best_is_the_first() {
    let mut stage = Stage::new(&["or no end/", "One/"]);
    for name in ["or no end", "One"] {
        let to = crate::tab::Moment::new(stage.path(name));
        stage.window.update(|app, _| {
            app.new_tab(app.panels.active(), to, true);
        });
    }
    stage.rest();
    stage.press("ctrl shift e");
    stage.write("one");
    let found = stage.labels("option");
    let at = |name: &str| found.iter().position(|it| it.starts_with(name)).unwrap();
    assert!(at("One") == 0 && at("or no end") > 0, "{found:?}");
}

#[test]
fn a_letter_marks_a_place_and_goes_back_to_it() {
    let mut stage = Stage::new(&["Work/a.txt", "Work/b.txt"]);
    let work = stage.path("Work");
    stage.go("Work");
    stage.press("down");
    stage.press("down");
    stage.run(Command::SetMark);
    let asked = format!("Press a letter for {}", stage.short("Work/b.txt"));
    assert!(stage.shows(&asked));
    stage.press("B");
    assert!(stage.app().over.dialog.is_none());
    assert_eq!(stage.app().saved.marks.get("b"), Some(&work.join("b.txt")));
    stage.press("alt up");
    stage.press("ctrl '");
    stage.press("z");
    assert!(stage.shows("Nothing is marked Z"));
    stage.press("b");
    assert_eq!(stage.app().tab().path, work);
    assert_eq!(stage.app().tab().cursor_path(), Some(work.join("b.txt")));
    stage.press("ctrl '");
    stage.press("delete");
    assert!(stage.shows("No marks yet: ") && stage.shows("M and a letter sets one"));
    assert!(stage.app().saved.marks.is_empty());
}

/// They are looked for while the list can be used.
#[test]
fn what_is_known_of_marks_is_theirs_after_one_was_forgotten() {
    let mut stage = Stage::new(&["Here/", "Still/"]);
    for (key, name) in [("a", "Here"), ("b", "Gone"), ("c", "Still")] {
        let path = stage.path(name);
        stage.app().saved.marks.insert(key.into(), path);
    }
    stage
        .window
        .update(|app, tx| app.run(Command::GoToMark, tx));
    stage.press("delete");
    let rows = stage.labels("option");
    let is_gone = |row: &String| row.ends_with("Not there any more");
    let gone: Vec<_> = rows.iter().filter(|row| is_gone(row)).collect();
    assert_eq!(gone, ["B, Gone, Not there any more"]);
}

#[test]
fn a_mark_that_is_gone_is_said() {
    let mut stage = Stage::new(&[]);
    let gone = stage.path("gone");
    stage.app().saved.marks.insert("g".into(), gone);
    stage.press("ctrl '");
    assert!(stage.shows("Not there any more"));
    stage.press("enter");
    assert!(stage.shows("“gone” is not there any more"));
}

#[test]
fn a_layout_is_laid_out_or_deleted_from_the_list() {
    let mut stage = Stage::new(&["Work/"]);
    stage.app().keep_layout("Alone".into());
    stage.press("ctrl shift p");
    stage.write("split right");
    stage.press("enter");
    assert_eq!(stage.app().panels.count(), 2);
    stage.app().keep_layout("Both".into());
    stage.run(Command::LoadLayout);
    assert!(stage.shows("2 panels, 2 tabs"));
    stage.write("alo");
    stage.press("enter");
    assert_eq!(stage.app().panels.count(), 1);
    stage.run(Command::DeleteLayout);
    stage.write("both");
    stage.press("enter");
    assert!(stage.shows("Delete the layout “Both”?"));
    stage.click("ask/0");
    assert!(stage.shows("No layout matches"), "the list is there again");
    let left: Vec<_> = stage.app().saved.layouts.keys().cloned().collect();
    assert_eq!(left, ["Alone"]);
}

#[test]
fn folders_below_are_reached_from_the_path() {
    let mut stage = Stage::new(&["Work/plans/x/", "Work/zeta/", "Work/note.txt"]);
    let work = stage.path("Work");
    stage.go("Work");
    stage.press("alt down");
    assert_eq!(stage.labels("option"), ["plans", "zeta", "note.txt"]);
    // To the folder above and back, with the one that was left marked.
    stage.press("alt left");
    assert_eq!(stage.labels("option"), ["Work"]);
    stage.press("alt right");
    stage.write("ze");
    stage.press("enter");
    assert_eq!(stage.app().tab().path, work.join("zeta"));
    // The sign after a step of the path opens the same, for that step.
    let home = stage.path("");
    let home = home.components().collect::<PathBuf>();
    let id = stage.app().panels.active();
    stage.click(&format!("below/{id}/{}", home.display()));
    assert_eq!(stage.labels("option"), ["Work"]);
    stage.press("escape");
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn folders_below_hang_from_the_panel_they_are_about() {
    let mut stage = Stage::new(&["Work/"]);
    stage.run(Command::SplitRight);
    let id = stage.app().panels.active();
    let find = |stage: &Stage, key: &str| {
        let elements = stage.window.elements();
        let found = elements
            .into_iter()
            .find(|it| it.key.as_deref() == Some(key));
        found.unwrap_or_else(|| panic!("no {key}")).rect[0]
    };
    let left = find(&stage, &format!("tools/{id}"));
    assert!(left > 300.0, "the new panel is beside the other one");
    stage.run(Command::SubfolderMenu);
    assert!(find(&stage, "below") >= left);
}

#[test]
fn a_path_can_be_plain_or_from_the_top() {
    let mut stage = Stage::new(&["Work/"]);
    stage.go("Work");
    let steps = stage.labels("link").len();
    stage.app().settings.compact_paths = false;
    stage.rest();
    assert!(stage.labels("link").len() > steps);
    stage.app().settings.compact_paths = true;
    stage.app().settings.breadcrumbs = false;
    stage.rest();
    assert!(stage.shows(&stage.short("Work")));
}

/// Where the sheet or the dialog that is open is: its top edge and its height.
fn stands(stage: &Stage) -> (f32, f32) {
    let elements = stage.window.elements();
    let open = elements.iter().find(|el| {
        let is_open = ["dialog", "alertdialog"].contains(&el.role);
        !el.exiting && is_open
    });
    let [_, top, _, high] = open.expect("something is open").rect;
    (top, high)
}

#[test]
fn a_sheet_is_as_high_as_what_it_found_and_its_top_stands_still() {
    let names: Vec<String> = (0..40).map(|n| format!("lamp {n}.rs")).collect();
    let mut files: Vec<&str> = names.iter().map(String::as_str).collect();
    files.push("pier.rs");
    let mut stage = Stage::new(&files);
    stage.app().settings.animations = false;
    let mut tops = Vec::new();
    for (command, path) in [
        (Command::QuickOpen, ""),
        (Command::GoTo, "~/"),
        (Command::SearchEverywhere, ""),
    ] {
        let mut find = |what: &str, rows: std::ops::Range<usize>| {
            stage.run(command);
            stage.write(&format!("{path}{what}"));
            stage.comes_to(what, |stage| {
                let elements = stage.window.elements();
                rows.contains(&elements.iter().filter(|el| el.role == "option").count())
            });
            let (top, high) = stands(&stage);
            tops.push(top);
            stage.press("escape");
            high
        };
        let (many, one) = (find("lamp", 9..99), find("pier", 1..2));
        assert!(one < 180.0, "{command:?} is {one} high around one row");
        assert!((500.0..560.0).contains(&many), "{command:?} is {many} high");
    }
    // What a dialog asks begins at the same height.
    stage.select(&["pier.rs"]);
    stage.run(Command::DeletePermanent);
    tops.push(stands(&stage).0);
    tops.dedup();
    assert!(
        tops.len() == 1 && (60.0..80.0).contains(&tops[0]),
        "{tops:?}"
    );
}

#[test]
fn what_is_typed_and_confirmed_in_one_go_is_opened() {
    let shown: fn(&Stage) -> Option<PathBuf> = |stage| stage.window.state.tab().cursor_path();
    let opened: fn(&Stage) -> Option<PathBuf> = |stage| Some(stage.window.state.tab().path.clone());
    for (command, words, key, to, is_there) in [
        (
            Command::QuickOpen,
            "wick",
            "enter",
            "lantern/src/wick.rs",
            shown,
        ),
        (
            Command::SearchEverywhere,
            "wick",
            "enter",
            "lantern/src/wick.rs",
            shown,
        ),
        (
            Command::CodeSearch,
            "flame",
            "ctrl enter",
            "lantern/src/wick.rs",
            shown,
        ),
        (
            Command::FocusFilter,
            "bra",
            "enter",
            "lantern/brass",
            opened,
        ),
    ] {
        let mut stage = Stage::new(&[
            "lantern/src/wick.rs",
            "lantern/src/oil.rs",
            "lantern/brass/",
            "lantern/a/",
        ]);
        std::fs::write(stage.path("lantern/src/wick.rs"), "fn flame() {}\n").unwrap();
        stage.go("lantern");
        stage.window.update(|app, tx| app.run(command, tx));
        stage.window.frame(FRAME);
        // Nothing is waited for from here on.
        for letter in words.chars() {
            stage.strike(&letter.to_string());
        }
        stage.strike(key);
        let to = stage.path(to);
        stage.comes_to(words, |stage| is_there(stage).as_ref() == Some(&to));
    }
}

/// The path behind it says where it is, but what was looked for is the name.
#[test]
fn a_short_name_is_not_cut_for_a_long_path_behind_it() {
    let deep = "a folder with quite a long name/".repeat(6);
    let file = format!("lamp/{deep}keeper.rs");
    let mut stage = Stage::new(&["lamp/.git/HEAD", &file]);
    stage.go("lamp");
    stage.run(Command::QuickOpen);
    stage.write("keeper");
    stage.sees("keeper.rs");
    let all = stage.window.elements();
    let cut = |words: &str| {
        let mut named = all.iter().filter_map(|el| Some((el.text.as_deref()?, el)));
        let found = named.find(|(text, _)| text.contains(words));
        found.map(|(_, el)| el.text_cut).unwrap()
    };
    let behind = format!("name{}a folder", std::path::MAIN_SEPARATOR);
    assert!(cut(&behind), "there is no room for all of it");
    assert!(!cut("keeper.rs"));
}
