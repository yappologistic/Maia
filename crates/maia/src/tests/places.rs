//! Go To: finding places, typing paths, and picking a folder.

use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf, is_separator};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use maia_base::can;

use super::Stage;
use crate::palette::Pick;

fn rows(stage: &Stage) -> Vec<String> {
    let rows = stage.labels("option").into_iter();
    // Behind the name is where it is.
    rows.map(|row| row.split(", ").next().unwrap().to_owned())
        .collect()
}

#[test]
fn places_are_listed_by_what_they_are_and_fold() {
    let mut stage = Stage::new(&["Work/", "letter.txt"]);
    let (work, gone) = (stage.path("Work"), stage.path("gone"));
    stage.app().saved.bookmarks = vec![work, gone];
    stage.press("ctrl p");
    assert!(stage.shows("Bookmarks"));
    assert!(rows(&stage).contains(&"Work".to_owned()));
    assert!(
        !rows(&stage).contains(&"gone".to_owned()),
        "it is not there any more"
    );
    stage.click("goto/row/head/Bookmarks");
    assert!(!rows(&stage).contains(&"Work".to_owned()));
    assert_eq!(stage.app().saved.collapsed_groups, ["goto:Bookmarks"]);
}

/// A name that looks like a path in the dress of a shell is that name where it came from here.
#[test]
fn a_strange_name_that_maia_wrote_is_no_dress() {
    if !can::DOTS_HIDE {
        // A backslash is never in a name there.
        return;
    }
    let mut stage = Stage::new(&["a\\ b/deep/", "a b/wrong/"]);
    let strange = stage.path("a\\ b");
    stage.go("a\\ b");
    let id = stage.app().panels.active();
    stage.app().go_on_from_here(id);
    stage.rest();
    assert!(stage.shows("deep") && !stage.shows("wrong"));
    stage.press("end");
    stage.write("dee");
    stage.rest();
    stage.press("enter");
    stage.rest();
    assert_eq!(stage.app().tab().path, strange.join("deep"));
}

/// What another program copied as a path is one here, in whatever dress it comes.
#[test]
fn a_path_from_elsewhere_is_gone_to() {
    let mut stage = Stage::new(&["My Files/100% o'clock/", "other/"]);
    let folder = stage.path("My Files/100% o'clock");
    let plain = folder.to_str().unwrap().to_owned();
    let mut ways = vec![
        format!("\"{plain}\""),
        maia_base::uri::from_path(&folder),
        plain.clone(),
    ];
    if can::DOTS_HIDE {
        // As a shell has it.
        ways.push(plain.replace('\'', "\\'").replace(' ', "\\ "));
        ways.push(format!("'{}'", plain.replace('\'', "'\\''")));
    }
    for way in ways {
        let home = stage.path("");
        let id = stage.app().panels.active();
        stage.app().go(id, crate::tab::Moment::new(home));
        stage.rest();
        stage.press("ctrl p");
        stage.write(&way);
        stage.rest();
        stage.press("enter");
        stage.rest();
        assert_eq!(stage.app().tab().path, folder, "{way}");
        assert!(stage.app().over.dialog.is_none(), "{way}");
    }
}

#[test]
fn a_place_is_found_by_its_name_wherever_it_is_known_from() {
    let mut stage = Stage::new(&["Projects/maia/", "Pictures/holiday/"]);
    let holiday = stage.path("Pictures/holiday");
    stage.app().saved.bookmarks = vec![holiday.clone()];
    stage.press("ctrl p");
    stage.write("hol");
    assert_eq!(
        rows(&stage),
        ["holiday", "Search your home folder for “hol”"]
    );
    stage.press("enter");
    assert_eq!(stage.app().tab().path, holiday);
    assert!(stage.app().over.dialog.is_none());
    stage.press("alt left");
    // This folder is only known from the list in the open tab.
    stage.press("ctrl p");
    stage.write("proj");
    stage.press("ctrl enter");
    assert_eq!(stage.app().panels.now().tabs().len(), 2);
    let projects = stage.path("Projects");
    assert_eq!(stage.app().tab().path, projects);
}

#[test]
fn a_path_is_typed_folder_by_folder() {
    let mut stage = Stage::new(&["Work/plans/a.txt", "Work/plans2/", "Work/.hidden/", "x.txt"]);
    let field = |stage: &mut Stage| {
        let finder = stage
            .app()
            .dialog_as::<crate::finder::Finder<crate::palette::Places>>();
        finder.unwrap().text().to_owned()
    };
    // As the system writes them, whatever was typed.
    let [home, work] = ["", "Work"].map(|name| {
        let path = stage.short(name);
        path.trim_end_matches(is_separator).to_owned() + MAIN_SEPARATOR_STR
    });
    stage.press("ctrl p");
    stage.write("~/wo");
    assert_eq!(rows(&stage), ["Work"]);
    stage.press("tab");
    assert_eq!(field(&mut stage), work);
    assert_eq!(
        rows(&stage),
        ["Work", "plans", "plans2"],
        "folders that are hidden stay so"
    );
    stage.press("down");
    stage.press("up");
    stage.press("tab");
    assert_eq!(rows(&stage), ["plans", "a.txt"]);
    stage.press("backspace");
    assert_eq!(field(&mut stage), work);
    stage.press("alt up");
    assert_eq!(field(&mut stage), home);
    stage.press("alt left");
    assert_eq!(field(&mut stage), work);
    stage.press("alt right");
    assert_eq!(field(&mut stage), home);
    stage.press("tab");
    stage.write(".h");
    assert_eq!(
        rows(&stage),
        [".hidden"],
        "going back marked the folder that was left"
    );
    stage.press("enter");
    let hidden = stage.path("Work/.hidden");
    assert_eq!(stage.app().tab().path, hidden);
}

/// A path that is pasted leads to its folder, not to the first one in it.
#[test]
fn a_whole_path_is_the_folder_that_it_names() {
    let mut stage = Stage::new(&["Work/plans/", "x.txt"]);
    let (home, work) = (stage.path("."), stage.path("Work"));
    for (typed, to) in [("~/Work/", &work), ("~", &home), ("~/Work", &work)] {
        stage.press("ctrl p");
        stage.write(typed);
        stage.press("enter");
        assert_eq!(&stage.app().tab().path, to, "{typed}");
    }
}

/// A folder comes before a file that fits as well, but not before the one that is typed.
#[test]
fn a_name_typed_as_it_is_comes_before_those_like_it() {
    let mut stage = Stage::new(&["Work/plan", "Work/plan2/"]);
    stage.press("ctrl p");
    stage.write("~/Work/plan");
    assert_eq!(rows(&stage), ["plan", "plan2"]);
}

#[test]
fn the_path_of_the_folder_is_there_to_copy_to_go_on_with_and_to_type_over() {
    let mut stage = Stage::new(&["Work/plans/deep/", "Work/plans/a.txt", "Music/"]);
    stage.go("Work");
    stage.press("ctrl l");
    assert_eq!(rows(&stage), ["Work", "plans"]);
    stage.press("ctrl c");
    let whole = stage
        .short("Work")
        .trim_end_matches(is_separator)
        .to_owned();
    assert_eq!(stage.copied(), whole + MAIN_SEPARATOR_STR);
    stage.press("tab");
    stage.write("de");
    assert_eq!(rows(&stage), ["deep"]);
    stage.press("enter");
    let deep = stage.path("Work/plans/deep");
    assert_eq!(stage.app().tab().path, deep);
    stage.press("ctrl l");
    stage.write("mus");
    stage.press("enter");
    let music = stage.path("Music");
    assert_eq!(stage.app().tab().path, music);
}

#[test]
fn a_path_that_is_not_there_is_said() {
    let mut stage = Stage::new(&["Work/"]);
    stage.press("ctrl p");
    stage.write("~/Nowhere/");
    assert!(stage.shows("Nothing in that folder matches"));
    stage.press("enter");
    assert!(stage.app().over.dialog.is_some());
    let nowhere = std::fs::metadata(stage.path("Nowhere/")).unwrap_err();
    assert!(stage.shows(&maia_base::say::error(&nowhere)));
    // An empty folder is there, though nothing is in it.
    stage.press("escape");
    stage.press("ctrl p");
    stage.write("~/Work/");
    stage.press("enter");
    let work = stage.path("Work");
    assert_eq!(stage.app().tab().path, work);
}

#[test]
fn a_folder_is_picked_unless_it_is_refused() {
    let mut stage = Stage::new(&["To/", "Not/", "file.txt"]);
    let (into, not) = (stage.path("To"), stage.path("Not"));
    let refused = not;
    stage.window.update(move |app, _| {
        app.pick_folder(Pick {
            title: "Move to".into(),
            yes: "Move here",
            refuses: Arc::new(move |path| (path == refused).then(|| "Not there".to_owned())),
            then: Box::new(|app, path: PathBuf, _| {
                app.notices
                    .say(format!("took {}", path.file_name().unwrap().display()));
            }),
        });
    });
    stage.rest();
    stage.write("~/");
    assert_eq!(rows(&stage), ["Home", "Not", "To"], "files are not offered");
    stage.press("down");
    stage.press("enter");
    assert!(stage.shows("Not there"));
    stage.write("To/");
    assert!(!stage.shows("Not there"));
    stage.press("enter");
    assert!(stage.shows("took To"));
    assert!(stage.app().over.dialog.is_none());
    assert_eq!(stage.app().saved.destinations, [into]);
}

fn pick(title: &str, refuses: impl Fn(&Path) -> Option<String> + Send + Sync + 'static) -> Pick {
    Pick {
        title: title.into(),
        yes: "Here",
        refuses: Arc::new(refuses),
        then: Box::new(|app, _, _| app.notices.say("it was taken")),
    }
}

/// It would go into a folder that was chosen for something else.
#[test]
fn an_answer_about_a_folder_is_not_for_the_next_question() {
    let mut stage = Stage::new(&["To/", "Other/"]);
    let (gate, opens) = channel::<()>();
    let opens = Mutex::new(opens);
    let slow = pick("Copy to", move |_| {
        let _ = opens.lock().unwrap().recv();
        None
    });
    stage.app().pick_folder(slow);
    stage.rest();
    stage.write("~/To/");
    stage.strike("enter");
    stage.strike("escape");
    stage.window.frame(super::FRAME);
    assert!(stage.app().over.dialog.is_none());
    let quick = pick("Move to", |_| None);
    stage.app().pick_folder(quick);
    drop(gate);
    stage.rest();
    assert!(stage.shows("Move to"), "it is still asked");
    assert!(!stage.shows("it was taken"));
    assert_eq!(stage.app().saved.destinations, [""; 0].map(PathBuf::from));
}

#[test]
fn an_address_is_connected_to() {
    let mut stage = Stage::new(&[]);
    stage.press("ctrl p");
    stage.write("smb://nas/media");
    if !can::NETWORK_PLACES {
        assert!(!stage.shows("Press Enter to connect"));
        assert!(stage.shows("Search your home folder"));
        return;
    }
    assert!(stage.shows("Press Enter to connect"));
    stage.press("enter");
    assert!(stage.app().over.dialog.is_none());
    stage.comes_to("nothing on this computer can: that is said", |stage| {
        !stage.app().notices.all().is_empty()
    });
}
