//! What is found, and what is done with it.

use std::path::Path;
use std::time::{Duration, SystemTime};

use maia_fs::tags;

use super::*;
use crate::find::demo;

mod clear;
mod sheets;

/// Files with something in them, by their text.
fn with_texts(stage: &mut Stage, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = stage.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    stage.run(Command::Refresh);
}

/// Says yes to the question at the foot of a sheet, once there was time to read it.
fn confirm(stage: &mut Stage) {
    // That is half a second on the clock of the window.
    for _ in 0..30 {
        stage.window.frame(FRAME);
    }
    stage.press("enter");
}

/// Says yes to a question about what nothing brings back, where Return is Cancel.
fn confirm_for_good(stage: &mut Stage, key: &str) {
    stage.pause();
    assert!(
        stage.is_ringed(&format!("{key}/no")),
        "Cancel has the keyboard"
    );
    stage.click(&format!("{key}/yes"));
}

#[test]
fn everything_is_found_by_name_and_shown_where_it_is() {
    let mut stage = Stage::new(&["Documents/letters/harbor.txt", "Music/"]);
    stage.run(Command::SearchEverywhere);
    stage.write("harb");
    stage.sees("harbor.txt");
    stage.press("enter");
    let file = stage.path("Documents/letters/harbor.txt");
    stage.comes_to("the file is shown", |stage| {
        stage.window.state.tab().cursor_path().as_ref() == Some(&file)
    });
    assert!(stage.app().over.dialog.is_none());
    // With Ctrl in a tab of its own.
    stage.run(Command::SearchEverywhere);
    stage.write("music");
    stage.sees("Music");
    stage.press("ctrl enter");
    assert_eq!(stage.app().panels.now().tabs().len(), 2);
}

#[test]
fn what_is_not_here_is_looked_for_everywhere_without_typing_it_again() {
    let mut stage = Stage::new(&["Documents/letters/harbor.txt", "Music/"]);
    let file = stage.path("Documents/letters/harbor.txt");
    let found = |stage: &mut Stage| {
        stage.sees("harbor.txt");
        stage.press("enter");
        stage.comes_to("the file is shown", |stage| {
            stage.window.state.tab().cursor_path().as_ref() == Some(&file)
        });
    };
    stage.press("ctrl p");
    stage.write("harb");
    stage.press("enter");
    found(&mut stage);
    stage.go("Music");
    stage.go("");
    stage.app().tab_mut().set_filter("harb");
    stage.rest();
    stage.click("search the home folder");
    found(&mut stage);
}

#[test]
fn files_opened_last_are_offered_before_anything_is_typed() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let (there, gone) = (stage.path("a.txt"), stage.path("gone.txt"));
    stage.app().saved.note_recent(&there);
    stage.app().saved.note_recent(&gone);
    stage.run(Command::SearchEverywhere);
    stage.sees("Opened last");
    assert!(!stage.shows("gone.txt"));
}

#[test]
fn what_files_are_about_is_found_once_it_is_turned_on() {
    let mut stage = Stage::new(&["Documents/a.txt", "Documents/b.txt"]);
    with_texts(
        &mut stage,
        &[
            (
                "Documents/a.txt",
                "The keeper has a new wick, and it was dark no more.\n",
            ),
            (
                "Documents/b.txt",
                "What it will cost: the budget for next year, all the money.\n",
            ),
        ],
    );
    stage.app().find.ollama = demo::model::start();
    stage.app().settings.semantic_folders = "~/Documents".into();
    stage.run(Command::SearchEverywhere);
    stage.click("everywhere/on");
    assert!(stage.app().settings.semantic_search);
    stage.sees("2 files read");
    stage.write("lighthouse");
    stage.sees("By meaning");
    assert!(stage.shows("a.txt") && !stage.shows("b.txt"));
}

#[test]
fn what_search_by_meaning_lacks_is_said() {
    let mut stage = Stage::new(&["Documents/a.txt"]);
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = nobody.local_addr().unwrap().port();
    drop(nobody);
    stage.app().find.ollama = Some(maia_find::meaning::Local::at(port));
    stage.run(Command::SearchEverywhere);
    stage.click("everywhere/on");
    stage.sees("Try Again");
    // Turned off again nothing of it is left.
    stage.app().settings.semantic_search = false;
    stage.window.update(|app, _| app.settings_changed());
    stage.sees("Turn On");
}

#[test]
fn text_in_files_is_found_and_the_line_is_shown() {
    let mut stage = Stage::new(&["c/"]);
    with_texts(
        &mut stage,
        &[
            ("a.txt", "one\nthe lamp is lit\n"),
            ("b.txt", "nothing here\n"),
            ("lamp.txt", "only its name says it\n"),
            ("c/d.txt", "a lamp further down\n"),
        ],
    );
    stage.run(Command::ContentSearch);
    assert!(stage.app().tab().searches_contents());
    stage.write("lamp");
    stage.comes_to("only the file with it", |stage| stage.names() == ["a.txt"]);
    stage.sees("the lamp is lit");
    // In the flat list it goes below the folder.
    stage.run(Command::ToggleFlatten);
    stage.comes_to("those below too", |stage| {
        stage.names() == ["a.txt", "d.txt"]
    });
    stage.press("escape");
    stage.press("escape");
    assert!(!stage.app().tab().searches_contents());
    assert!(stage.names().contains(&"b.txt".to_owned()));
}

#[test]
fn a_filter_that_finds_nothing_leads_further_with_what_was_typed() {
    let mut stage = Stage::new(&["c/"]);
    let texts = [("a.txt", "the lamp is lit\n"), ("c/d.txt", "a lantern\n")];
    with_texts(&mut stage, &texts);
    stage.app().tab_mut().set_filter("lamp");
    stage.rest();
    stage.click("look inside the files");
    stage.comes_to("the file with it", |stage| stage.names() == ["a.txt"]);
    stage.app().tab_mut().set_filter("lantern");
    stage.comes_to("nothing", |stage| {
        stage.shows("No file here has “lantern” in it")
    });
    stage.click("look in the folders too");
    stage.comes_to("the line below", |stage| stage.shows("d.txt"));
}

const LAMP: &str = "fn lamp() {\n    // TODO: light it\n    light(\"Lamp\");\n}\n";

#[test]
fn code_is_searched_and_what_is_found_can_be_shown() {
    let mut stage = Stage::new(&["src/"]);
    with_texts(
        &mut stage,
        &[
            ("src/lamp.rs", LAMP),
            ("src/other.rs", "fn lamps() {}\n"),
            (".git/HEAD", "ref: refs/heads/main\n"),
            (".gitignore", "target\n"),
            ("target/lamp.rs", LAMP),
        ],
    );
    stage.run(Command::CodeSearch);
    stage.write("lamp");
    stage.sees("3 lines in 2 files");
    stage.press("switch c");
    stage.sees("2 lines in 2 files");
    stage.press("switch w");
    stage.sees("1 line in 1 file");
    stage.press("switch w");
    stage.press("ctrl enter");
    let file = stage.path("src/lamp.rs");
    stage.comes_to("the file is shown", |stage| {
        stage.window.state.tab().cursor_path().as_ref() == Some(&file)
    });
    // The same is there the next time.
    stage.run(Command::CodeSearch);
    stage.sees("2 lines in 2 files");
}

#[test]
fn folding_a_file_leaves_the_keyboard_at_its_line() {
    let mut stage = Stage::new(&["src/"]);
    with_texts(
        &mut stage,
        &[("src/a.rs", "lamp\n"), ("src/b.rs", "lamp\n")],
    );
    stage.run(Command::CodeSearch);
    stage.write("lamp");
    stage.sees("2 lines in 2 files");
    let place = |stage: &mut Stage| {
        stage.press("ctrl shift c");
        stage.copied()
    };
    stage.press("down");
    let second = place(&mut stage);
    assert!(second.ends_with(":1"), "{second}");
    // The file above it, which is a row less then.
    stage.click("code/list/0");
    assert_eq!(place(&mut stage), second);
    // The one it is in, folded and unfolded again.
    stage.click("code/list/1");
    assert_eq!(place(&mut stage), second.trim_end_matches(":1"));
    stage.click("code/list/1");
    assert_eq!(place(&mut stage), second);
}

#[test]
fn what_is_found_far_along_a_line_is_in_sight() {
    let line = format!("let words = [{}\"needle\"];\n", "\"straw\", ".repeat(18));
    for (wide, most) in [(420.0, 20), (1180.0, 60)] {
        let mut stage = Stage::sized((wide, 700.0), &["src/"]);
        with_texts(&mut stage, &[("src/a.rs", &line)]);
        stage.run(Command::CodeSearch);
        stage.write("needle");
        stage.sees("1 line in 1 file");
        let elements = stage.window.elements();
        let mut texts = elements.iter().filter_map(|el| el.text.as_deref());
        let shown = texts.find(|text| text.contains("\"needle\"")).unwrap();
        assert!(shown.starts_with('…'), "{shown}");
        assert!(shown.find("needle").unwrap() < most, "{shown}");
        // One at the start is shown from there.
        stage.press("ctrl a");
        stage.write("let words");
        stage.comes_to("the whole line", |stage| stage.shows("let words = ["));
    }
}

#[test]
fn an_expression_that_is_none_is_said_to_be_none() {
    let mut stage = Stage::new(&["a.rs"]);
    stage.run(Command::CodeSearch);
    stage.press("switch r");
    stage.write("a(");
    stage.sees("Not a regular expression");
}

#[test]
fn a_line_of_code_is_opened_in_the_editor() {
    let mut stage = Stage::new(&["src/"]);
    with_texts(&mut stage, &[("src/lamp.rs", LAMP)]);
    let told = stage.folder.path().join("told");
    stage.tool("kate", &format!("echo \"$@\" > '{}'", told.display()));
    stage.app().settings.editor = "kate".into();
    stage.run(Command::FindTodos);
    stage.sees("1 TODO");
    stage.press("enter");
    stage.comes_to("the editor runs", |_| told.exists());
    stage.comes_to("it was told the line", |_| {
        let told = std::fs::read_to_string(&told).unwrap();
        told.contains("lamp.rs") && told.contains('2')
    });
    assert!(
        stage.app().over.dialog.is_some(),
        "the list of what is left stays"
    );
}

#[test]
fn a_file_of_the_project_opens_from_a_few_letters() {
    let mut stage = Stage::new(&["lamp/.git/HEAD", "lamp/src/deep/keeper.rs", "lamp/b.rs"]);
    let folder = stage.path("lamp/src");
    let id = stage.app().panels.active();
    stage
        .window
        .update(|app, _| app.go(id, crate::tab::Moment::new(folder.clone())));
    stage.rest();
    stage.run(Command::QuickOpen);
    stage.write("kee");
    stage.sees("keeper.rs");
    stage.press("enter");
    let file = stage.path("lamp/src/deep/keeper.rs");
    stage.comes_to("the file is shown", |stage| {
        stage.window.state.tab().cursor_path().as_ref() == Some(&file)
    });
}

#[test]
fn a_file_of_the_project_is_edited_or_opened_behind() {
    let mut stage = Stage::new(&["lamp/.git/HEAD", "lamp/a.rs", "lamp/b.rs"]);
    let told = stage.folder.path().join("told");
    stage.tool("kate", &format!("echo \"$@\" > '{}'", told.display()));
    stage.app().settings.editor = "kate".into();
    stage.go("lamp");
    stage.run(Command::QuickOpen);
    stage.sees("2 files");
    for name in ["a.rs", "b.rs"] {
        stage.middle_click(&format!("quick/row/{name}"));
    }
    assert!(stage.app().over.dialog.is_some(), "for more of them");
    let tabs = stage.app().panels.now();
    assert_eq!((tabs.tabs().len(), tabs.front()), (3, 0));
    stage.write("b.rs");
    for by_key in [true, false] {
        if by_key {
            stage.press("shift enter");
        } else {
            stage.run(Command::QuickOpen);
            stage.sees("2 files");
            stage.hold("shift");
            stage.click("quick/row/b.rs");
            stage.hold("");
        }
        assert!(stage.written(&told).contains("b.rs"));
        assert!(stage.app().over.dialog.is_none());
        std::fs::remove_file(&told).unwrap();
    }
}

#[test]
fn a_project_is_there_as_it_was_left() {
    let mut stage = Stage::new(&["one/.git/HEAD", "one/src/", "two/.git/HEAD"]);
    let id = stage.app().panels.active();
    let deep = stage.path("one/src");
    stage
        .window
        .update(|app, _| app.go(id, crate::tab::Moment::new(deep.clone())));
    stage.rest();
    for (typed, at) in [("two", "two"), ("one", "one/src")] {
        stage.run(Command::RecentProjects);
        stage.sees("2 projects");
        stage.write(typed);
        stage.comes_to("only that project", |stage| {
            stage.shows(typed) && !stage.shows("2 projects")
        });
        stage.press("enter");
        let at = stage.path(at);
        assert_eq!(stage.app().tab().path, at);
    }
}

#[test]
fn return_on_a_button_of_a_finder_is_for_the_button() {
    let mut stage = Stage::new(&["one/.git/HEAD"]);
    stage.run(Command::RecentProjects);
    stage.sees("1 project");
    stage
        .window
        .update(|_, tx| tx.focus("projects/which/1", true));
    stage.press("enter");
    assert!(stage.app().over.dialog.is_some());
    assert!(!stage.shows("1 project"), "only what is unsaved");
}

#[test]
fn a_project_says_what_is_unsaved_in_it() {
    let mut stage = Stage::harbor(crate::git::demo::clean);
    stage.write_file("README.md", "changed\n");
    stage.run(Command::RecentProjects);
    stage.comes_to("git was asked about it", |stage| {
        let rows = stage.labels("option");
        rows.iter().any(|row| row.contains("1 changed file"))
    });
}

#[test]
fn a_task_runs_in_a_terminal() {
    let mut stage = Stage::new(&["a.txt"]);
    with_texts(
        &mut stage,
        &[("Makefile", "build:\n\tcc a.c\n\nclean:\n\trm a\n")],
    );
    let out = stage.terminal_tool();
    stage.run(Command::RunTask);
    stage.sees("clean");
    stage.write("clea");
    stage.press("enter");
    let told = stage.written(&out);
    assert!(told.contains("make") && told.contains("clean"), "{told}");
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn a_filter_is_kept_as_a_smart_folder() {
    let mut stage = Stage::new(&["a.txt", "b.md", "in/c.md"]);
    stage.app().tab_mut().set_filter("ext:md");
    stage.rest();
    stage.run(Command::SaveSmart);
    stage.write("Notes");
    stage.press("enter");
    let smart = stage.app().saved.smart.clone();
    assert_eq!(smart.len(), 1);
    assert_eq!((&*smart[0].name, &*smart[0].query), ("Notes", "ext:md"));
    stage.comes_to("it is searched", |stage| stage.names() == ["b.md", "c.md"]);
    // Its row in the sidebar goes there too.
    stage.run(Command::Home);
    stage.click(&format!("smart/{}", smart[0].id));
    stage.comes_to("it is searched", |stage| stage.names() == ["b.md", "c.md"]);
}

#[test]
fn a_smart_folder_is_made_changed_renamed_and_removed() {
    let mut stage = Stage::new(&["a.txt", "in/c.md"]);
    stage.run(Command::NewSmart);
    stage.write("Texts");
    stage.press("tab");
    stage.press("ctrl a");
    stage.write("~/nowhere");
    stage.press("enter");
    assert!(
        stage.app().over.dialog.is_some(),
        "a folder that is not there"
    );
    stage.press("ctrl a");
    stage.write("~/in");
    stage.press("tab");
    stage.write("ext:md");
    stage.press("enter");
    let root = stage.path("in");
    let smart = stage.app().saved.smart.clone();
    assert_eq!((smart.len(), &smart[0].root), (1, &root));
    stage.comes_to("it is searched", |stage| stage.names() == ["c.md"]);
    let id = smart[0].id;
    let choose = |stage: &mut Stage, item: &str| {
        stage
            .window
            .update(|app, tx| crate::find::smart_menu(app, id, tx));
        stage.rest();
        pick(stage, item);
    };
    choose(&mut stage, "Rename…");
    stage.write("Notes");
    stage.press("enter");
    assert_eq!(stage.app().saved.smart[0].name, "Notes");
    choose(&mut stage, "Edit…");
    stage.press("tab");
    stage.press("tab");
    stage.press("ctrl a");
    stage.write("ext:txt");
    stage.press("enter");
    assert_eq!(stage.app().saved.smart[0].query, "ext:txt");
    stage.comes_to("the list follows", |stage| stage.names().is_empty());
    choose(&mut stage, "Remove from Sidebar");
    assert_eq!(stage.app().saved.smart, []);
}

/// Chooses the line of the open menu that says `item`.
fn pick(stage: &mut Stage, item: &str) {
    let elements = stage.window.elements();
    let line = elements
        .iter()
        .find(|el| el.role.starts_with("menuitem") && el.label.as_deref() == Some(item));
    let key = line.and_then(|el| el.key.clone());
    stage.click(&key.unwrap_or_else(|| panic!("no {item}")));
}

#[test]
fn a_tag_is_renamed_and_removed_on_every_file() {
    let mut stage = Stage::new(&["a.txt", "in/b.txt", "c.txt"]);
    for (name, given) in [("a.txt", "work"), ("in/b.txt", "Work"), ("c.txt", "home")] {
        tags::write(&stage.path(name), &[given.to_owned()]).unwrap();
    }
    stage.app().saved.tags = vec!["work".into(), "Red".into()];
    stage.rest();
    let choose = |stage: &mut Stage, tag: &str, item: &str| {
        stage
            .window
            .update(|app, tx| crate::find::tag_menu(app, tag, tx));
        stage.rest();
        pick(stage, item);
    };
    choose(&mut stage, "work", "Rename Tag…");
    stage.write("office");
    stage.press("enter");
    let read = |stage: &Stage, name: &str| tags::read(&stage.path(name));
    stage.comes_to("both files have it", |stage| {
        read(stage, "a.txt") == ["office"] && read(stage, "in/b.txt") == ["office"]
    });
    stage.sees("2 files now tagged");
    assert_eq!(read(&stage, "c.txt"), ["home"]);
    assert_eq!(stage.app().saved.tags, ["office", "Red"]);
    // The menu of a colour has no other name to give.
    stage
        .window
        .update(|app, tx| crate::find::tag_menu(app, "Red", tx));
    stage.rest();
    assert!(!stage.shows("Rename Tag…"));
    stage.press("escape");
    choose(&mut stage, "office", "Remove from All Files…");
    stage.sees("2 files in your home folder have it. The files stay as they are otherwise.");
    assert_eq!(read(&stage, "a.txt"), ["office"], "it asks first");
    stage.click("tag-remove/yes");
    stage.comes_to("no file has it", |stage| {
        read(stage, "a.txt").is_empty() && read(stage, "in/b.txt").is_empty()
    });
    assert_eq!(stage.app().saved.tags, ["Red"]);
    stage.sees("Removed “office” from 2 files");
    stage.run(Command::Undo);
    stage.comes_to("they have it again", |stage| {
        read(stage, "a.txt") == ["office"]
    });
}

#[test]
fn a_question_that_comes_late_waits_for_the_dialog_that_is_open() {
    let mut stage = Stage::new(&["a.txt"]);
    tags::write(&stage.path("a.txt"), &["work".to_owned()]).unwrap();
    stage.run(Command::SaveLayout);
    stage.write("wo");
    stage.app().drop_tag("work".into());
    stage.comes_to("the files are found", |stage| {
        stage.window.state.later.is_empty()
    });
    stage.write("rk");
    stage.press("enter");
    assert!(stage.app().saved.layouts.contains_key("work"));
    stage.sees("Remove the tag “work”?");
}

#[test]
fn the_filter_offers_what_it_knows_and_says_what_it_does_not() {
    let mut stage = Stage::new(&["a.txt", "b.md"]);
    let id = stage.app().panels.active();
    stage.run(Command::FocusFilter);
    stage.click(&format!("{id}/known"));
    pick(&mut stage, "Ending in, ext:jpg,png");
    assert_eq!(stage.app().tab().filter.text, "ext:jpg,png");
    // The example is chosen, to be typed over.
    stage.write("md");
    assert_eq!(stage.app().tab().filter.text, "ext:md");
    assert_eq!(stage.names(), ["b.md"]);
    stage.app().tab_mut().set_filter("/a(/");
    stage.rest();
    stage.sees("“/a(/” is not a regular expression");
}

#[test]
fn the_timeline_has_what_changed_last() {
    let mut stage = Stage::new(&["new.txt", "in/newer.txt", "old.txt"]);
    let long_ago = SystemTime::now() - Duration::from_hours(90 * 24);
    let old = std::fs::File::options()
        .write(true)
        .open(stage.path("old.txt"))
        .unwrap();
    old.set_modified(long_ago).unwrap();
    stage.click("timeline");
    stage.comes_to("both new ones", |stage| {
        let mut names = stage.names();
        names.sort();
        names == ["new.txt", "newer.txt"]
    });
    stage.called("button", "Today, 2 items");
}

/// They are found in any order, and those that come first are not the newest.
#[test]
fn the_timeline_begins_with_the_newest_however_many_there_are() {
    let names: Vec<String> = (0..4_000)
        .map(|at| format!("{}/{at}.txt", at / 100))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&names);
    stage.click("timeline");
    stage.comes_to("all of them", |stage| stage.names().len() == 4_000);
    stage.called("button", "Today, 4,000 items");
}
