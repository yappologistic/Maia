//! Sheets about the folder that is shown: its types, a pattern, earlier versions, sorting it,
//! and what uses it.

use std::process::Stdio;

use maia_base::can;
use maia_base::tool::Running;

use super::*;

#[test]
fn only_the_types_that_are_chosen_are_listed() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.md", "d/"]);
    stage.run(Command::TypesFilter);
    stage.write("md");
    stage.press("space");
    assert_eq!(stage.names(), ["c.md"]);
    stage.press("escape");
    stage.sees("filtered out");
    assert_eq!(stage.app().is_on(Command::TypesFilter), Some(true));
    stage.run(Command::TypesFilter);
    stage.click("types/none");
    assert_eq!(stage.names(), ["d", "a.txt", "b.txt", "c.md"]);
}

#[test]
fn items_are_chosen_by_a_pattern() {
    let mut stage = Stage::new(&["a1.txt", "a2.txt", "b1.txt", "a3.md"]);
    stage.run(Command::SelectMatching);
    stage.write("a?.txt");
    stage.sees("2 of 4 items match");
    stage.press("enter");
    assert_eq!(stage.chosen(), ["a1.txt", "a2.txt"]);
    // What was chosen stays, and the keyboard with it.
    stage.click(&stage.item("b1.txt"));
    stage.run(Command::SelectMatching);
    stage.write("*.md");
    stage.press("enter");
    assert_eq!(stage.chosen(), ["a3.md", "b1.txt"]);
    stage.press("down");
    assert_eq!(stage.chosen(), ["b1.txt"], "it is on the last one");
}

#[test]
fn a_folder_is_sorted_and_put_back() {
    let mut stage = Stage::new(&["a.txt", "b.mp3", "keep/"]);
    stage.run(Command::TidyFolder);
    stage.sees("2 files into 2 folders");
    stage.press("enter");
    stage.comes_to("they are sorted", |stage| {
        !stage.is("a.txt") && !stage.is("b.mp3")
    });
    assert!(stage.is("Documents/a.txt") && stage.is("Music/b.mp3") && stage.is("keep"));
    stage.run(Command::Undo);
    stage.comes_to("they are back", |stage| {
        stage.is("a.txt") && stage.is("b.mp3")
    });
    assert!(!stage.is("Documents") && !stage.is("Music"));
}

#[test]
fn a_version_takes_the_place_of_the_file_or_one_beside_it() {
    if !can::SNAPSHOTS {
        return;
    }
    for beside in [true, false] {
        let mut stage = Stage::new(&["a.txt"]);
        let home = stage.path("");
        demo::make(&home).unwrap();
        let (file, table) = demo::snapshots(&home).unwrap();
        let now = std::fs::read_to_string(&file).unwrap();
        stage.window.update(|app, _| {
            let found = maia_find::versions::Versions::start(
                file.clone(),
                move || maia_base::mounts::written(&table),
                app.engines.bell.wake(),
            );
            crate::find::show_versions(app, found, file.clone());
        });
        stage.sees("before the update");
        stage.press("down");
        stage.sees("Is the lamp broken?");
        stage.click(if beside {
            "versions/copy"
        } else {
            "versions/restore"
        });
        let text = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
        if beside {
            let folder = file.parent().unwrap().to_path_buf();
            stage.comes_to("a file beside it", |_| {
                let mut all = std::fs::read_dir(&folder).unwrap().flatten();
                all.any(|other| {
                    other.path() != file && text(&other.path()).contains("Is the lamp broken?")
                })
            });
            assert_eq!(text(&file), now);
        } else {
            stage.comes_to("it is the earlier one", |_| {
                text(&file).contains("Is the lamp broken?")
            });
            stage.rest();
            stage.run(Command::Undo);
            stage.comes_to("it is the later one", |_| text(&file) == now);
        }
    }
}

#[test]
fn a_file_without_snapshots_says_so() {
    let mut stage = Stage::new(&["a.txt", "d/"]);
    stage.press("down");
    assert!(
        !stage.app().can(Command::PreviousVersions),
        "a folder has none"
    );
    stage.press("down");
    assert_eq!(stage.app().can(Command::PreviousVersions), can::SNAPSHOTS);
    if !can::SNAPSHOTS {
        return;
    }
    stage.run(Command::PreviousVersions);
    stage.comes_to("it says so", |stage| {
        let app = &stage.window.state;
        app.over.dialog.is_some() && stage.shows("snapshot")
    });
}

/// A program that waits with `input` open, and ends with the test.
fn waits(input: impl Into<Stdio>) -> Running {
    let tool = Tools::system().tool("sleep").unwrap().arg("60");
    let running = tool.start(input.into(), Stdio::null(), Stdio::null());
    running.unwrap()
}

#[test]
fn a_program_that_uses_a_file_is_stopped_once_that_is_confirmed() {
    let mut stage = Stage::new(&["film.mkv", "b.txt"]);
    let open = std::fs::File::open(stage.path("film.mkv")).unwrap();
    let mut program = waits(open);
    stage.press("end");
    stage.run(Command::WhatsUsing);
    stage.sees(&format!("PID {}", program.child.id()));
    stage.press("enter");
    stage.sees("Cancel");
    assert!(program.child.try_wait().unwrap().is_none(), "it asks first");
    stage.press("escape");
    assert!(
        stage.app().over.dialog.is_some(),
        "Escape is for the question"
    );
    assert!(!stage.shows("Cancel"));
    // Return is Cancel, as what the program had not saved would be lost.
    stage.press("enter");
    stage.sees("Cancel");
    confirm(&mut stage);
    assert!(!stage.shows("Cancel"));
    assert!(program.child.try_wait().unwrap().is_none());
    stage.press("enter");
    confirm_for_good(&mut stage, "holders");
    // One that can't be asked, as it has no window there, is only ended after another yes.
    let child = std::cell::RefCell::new(&mut program.child);
    let has_ended = || child.borrow_mut().try_wait().unwrap().is_some();
    stage.comes_to("it ends", |stage| has_ended() || stage.shows("Force Stop"));
    if !has_ended() {
        confirm_for_good(&mut stage, "holders");
        stage.comes_to("it is ended", |_| has_ended());
    }
}

/// Elsewhere a program is not given a port of another one.
#[cfg(unix)]
#[test]
fn a_port_is_found_by_its_number() {
    let mut stage = Stage::new(&["a.txt"]);
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let number = port.local_addr().unwrap().port().to_string();
    // The window's own ports are not listed, so another program has it.
    let mut program = waits(std::os::fd::OwnedFd::from(port));
    stage.run(Command::WhatsUsingPort);
    stage.write(&number);
    stage.sees(&format!("PID {} · TCP · 127.0.0.1", program.child.id()));
    assert!(program.child.try_wait().unwrap().is_none());
}
