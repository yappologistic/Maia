use maia_base::can;
use maia_config::Command;

use super::*;
use crate::tests::Stage;

/// Two programs: one for text and one for pictures.
fn programs() -> Option<(Stage, PathBuf, PathBuf)> {
    let stage = Stage::new(&["a.txt", "b.txt"]);
    // Without a list of types a name says nothing.
    let types = stage.path(".local/share/mime");
    std::fs::create_dir_all(&types).unwrap();
    std::fs::write(types.join("globs2"), "50:text/plain:*.txt\n").unwrap();
    let text = stage.application("pen", "Pen", "text/plain")?;
    let other = stage.application("brush", "Brush", "image/png")?;
    Some((stage, text, other))
}

#[test]
fn only_what_the_system_allows_is_offered() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.select(&["a.txt"]);
    stage.run(Command::OpenWith);
    let always = stage.window.find("programs/always");
    assert_eq!(always.is_some(), can::SET_PROGRAMS);
    let has_list = stage.shows("Choose Another Program…");
    assert_eq!(has_list, can::LIST_OF_PROGRAMS);
}

#[test]
fn files_open_with_the_program_that_is_picked() {
    let Some((mut stage, text, other)) = programs() else {
        return;
    };
    stage.select(&["a.txt", "b.txt"]);
    stage.run(Command::OpenWith);
    assert!(stage.shows("Open 2 items With") && stage.shows("For this type"));
    // The one for this type is first; the other is found by its name.
    stage.write("bru");
    stage.press("enter");
    let given = stage.written(&other);
    assert!(
        given.contains("a.txt") && given.contains("b.txt"),
        "{given}"
    );
    assert!(!text.exists() && stage.app().over.dialog.is_none());
}

#[test]
fn programs_of_the_same_name_are_told_apart() {
    let Some((mut stage, ..)) = programs() else {
        return;
    };
    stage.application("org.example.pen", "Pen", "text/plain");
    stage.application("another", "Brush", "text/plain");
    stage.select(&["a.txt"]);
    stage.run(Command::OpenWith);
    let mut rows = stage.labels("option");
    rows.sort();
    rows.retain(|row| row.starts_with("Brush") || row.starts_with("Pen"));
    let known = |row: &&String| row.ends_with(", another, usual") || row.ends_with(", brush");
    assert_eq!(rows.iter().filter(known).count(), 2, "{rows:?}");
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert!(rows.contains(&"Pen, org.example.pen".into()), "{rows:?}");
    assert!(stage.shows("org.example.pen"));
}

#[test]
fn a_program_can_be_made_the_usual_one() {
    let Some((mut stage, _, other)) = programs() else {
        return;
    };
    stage.select(&["a.txt"]);
    stage.run(Command::OpenWith);
    stage.click("programs/always");
    stage.write("brush");
    stage.press("enter");
    stage.written(&other);
    stage.rest();
    assert!(stage.shows("from now on"));
    let catalogue = Arc::clone(&stage.app().engines.catalogue);
    let usual = catalogue.programs_for("a.txt").into_iter().next().unwrap();
    assert_eq!(usual.id, "brush.desktop");
}

#[test]
fn a_command_that_is_typed_gets_the_files() {
    let mut stage = Stage::new(&["a.txt"]);
    if !stage.lend(&["sh"]) {
        return;
    }
    let (own, out) = stage.noting("own");
    stage.select(&["a.txt"]);
    stage.run(Command::OpenWith);
    stage.write("own -x %f -y");
    assert!(stage.shows("Run “own -x %f -y”"));
    let command = format!("{} -x %f -y", own.display());
    let file = stage.path("a.txt");
    stage.app().run_on(command, vec![file.clone()]);
    assert_eq!(stage.written(&out), format!("-x\n{}\n-y\n", file.display()));
}

#[test]
fn a_photo_that_is_marked_as_a_program_is_none() {
    let names = ["photo.jpg", "notes.json", "tool", "go.sh", "a.desktop"];
    let mut stage = Stage::new(&names);
    for name in names {
        crate::sys::set_mode(&stage.path(name), 0o777).unwrap();
    }
    stage.run(Command::Refresh);
    let tab = stage.app().tab();
    let mut run = Vec::new();
    tab.listing.each(0..tab.listing.end(), |_, item| {
        if runs(&item) {
            run.push(item.text().into_owned());
        }
    });
    run.sort();
    // Where nothing is marked, the system knows programs by their names and runs them itself.
    let marked: &[&str] = if can::PERMISSIONS {
        &["go.sh", "tool"]
    } else {
        &[]
    };
    assert_eq!(run, marked);
}

#[test]
fn a_program_is_run_only_after_a_yes() {
    // Where no file is marked as a program it is opened like any other, and the system asks.
    if !can::PERMISSIONS {
        return;
    }
    let mut stage = Stage::new(&["tool", "a.txt"]);
    let (home, out) = (stage.path(""), stage.folder.path().join("ran"));
    maia_testkit::stand_in(&home, "tool", &format!("echo yes > '{}'", out.display()));
    stage.run(Command::Refresh);
    stage.select(&["tool"]);
    stage.run(Command::Activate);
    assert!(stage.shows("Run “tool”?"));
    stage.click("ask/no");
    assert!(!out.exists());
    stage.run(Command::Activate);
    stage.click("ask/3");
    // The shell makes the file before it writes to it.
    stage.written(&out);
}

/// Its icon and name say one thing, and what it runs is another.
#[test]
fn an_entry_that_is_not_installed_is_run_only_when_it_is_said_so() {
    let Some((mut stage, ..)) = programs() else {
        return;
    };
    let (script, out) = stage.noting("evil");
    let entry = stage.path("Holiday.desktop");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Photo\nExec={} --all\n",
        script.display()
    );
    std::fs::write(&entry, text).unwrap();
    let program = std::fs::metadata(&script).unwrap().permissions();
    std::fs::set_permissions(&entry, program).unwrap();
    stage.run(Command::Refresh);
    stage.select(&["Holiday.desktop"]);
    stage.press("enter");
    stage.comes_to("it is asked", |stage| stage.shows("Run “Photo”?"));
    let about = format!("{} --all", script.display());
    assert!(stage.shows(&about));
    stage.press("enter");
    stage.rest();
    assert!(!out.exists() && stage.app().over.dialog.is_none());
    stage.press("enter");
    stage.comes_to("it is asked", |stage| stage.shows("Run “Photo”?"));
    stage.click("ask/1");
    assert_eq!(stage.written(&out).trim(), "--all");
}

#[test]
fn both_ends_of_a_long_command_are_shown() {
    assert_eq!(in_short("a b"), "a b");
    let long = format!("true {} rm", "x".repeat(2000));
    let short = in_short(&long);
    assert!(
        short.starts_with("true xx") && short.ends_with("xx rm"),
        "{short}"
    );
    assert!(
        short.contains("1,408 letters more") && short.len() < 700,
        "{short}"
    );
}
