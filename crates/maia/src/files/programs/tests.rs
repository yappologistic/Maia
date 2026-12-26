use std::os::unix::fs::PermissionsExt;

use maia_config::Command;

use super::*;
use crate::tests::Stage;

/// Two programs: one for text and one for pictures.
fn programs() -> (Stage, PathBuf, PathBuf) {
    let stage = Stage::new(&["a.txt", "b.txt"]);
    let mut stage = stage;
    let text = stage.application("pen", "Pen", "text/plain");
    let other = stage.application("brush", "Brush", "image/png");
    // Without a list of types a name says nothing.
    let types = stage.path(".local/share/mime");
    std::fs::create_dir_all(&types).unwrap();
    std::fs::write(types.join("globs2"), "50:text/plain:*.txt\n").unwrap();
    stage.app().engines.catalogue.refresh();
    (stage, text, other)
}

#[test]
fn files_open_with_the_program_that_is_picked() {
    let (mut stage, text, other) = programs();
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
    assert!(!text.exists() && stage.app().dialog.is_none());
}

#[test]
fn a_program_can_be_made_the_usual_one() {
    let (mut stage, _, other) = programs();
    stage.select(&["a.txt"]);
    stage.run(Command::OpenWith);
    stage.click("programs/always");
    stage.write("brush");
    stage.press("enter");
    stage.written(&other);
    stage.rest();
    assert!(stage.shows("from now on"));
    let catalogue = Arc::clone(&stage.app().engines.catalogue);
    let (types, all) = (catalogue.types(), catalogue.applications());
    let usual = all.default_for("text/plain", &types).unwrap();
    assert_eq!(usual.id, "brush.desktop");
}

#[test]
fn a_command_that_is_typed_gets_the_files() {
    let (mut stage, ..) = programs();
    if !stage.lend(&["sh"]) {
        return;
    }
    let out = stage.folder.path().join("own.out");
    let script = format!(
        "printf '%s ' \"$@\" > {0}.part; mv {0}.part {0}",
        out.display()
    );
    stage.tool("own", &script);
    stage.select(&["a.txt"]);
    stage.run(Command::OpenWith);
    stage.write("own -x %f -y");
    assert!(stage.shows("Run “own -x %f -y”"));
    let command = stage.folder.path().join("tools/own");
    let command = format!("{} -x %f -y", command.display());
    let file = stage.path("a.txt");
    stage.app().run_on(command, vec![file.clone()]);
    assert_eq!(stage.written(&out), format!("-x {} -y ", file.display()));
}

#[test]
fn a_photo_that_is_marked_as_a_program_is_none() {
    let names = ["photo.jpg", "notes.json", "tool", "go.sh", "a.desktop"];
    let mut stage = Stage::new(&names);
    for name in names {
        let marked = std::fs::Permissions::from_mode(0o777);
        std::fs::set_permissions(stage.path(name), marked).unwrap();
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
    assert_eq!(run, ["go.sh", "tool"]);
}

#[test]
fn a_program_is_run_only_after_a_yes() {
    let mut stage = Stage::new(&["tool", "a.txt"]);
    let (program, out) = (stage.path("tool"), stage.folder.path().join("ran"));
    std::fs::write(
        &program,
        format!("#!/bin/sh\necho yes > {}\n", out.display()),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    stage.run(Command::Refresh);
    stage.select(&["tool"]);
    stage.run(Command::Activate);
    assert!(stage.shows("Run “tool”?"));
    stage.click("ask/no");
    assert!(!out.exists());
    stage.run(Command::Activate);
    stage.click("ask/3");
    // The shell makes the file before it writes to it.
    while stage.written(&out).is_empty() {}
}
