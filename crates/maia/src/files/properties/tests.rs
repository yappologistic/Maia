use std::fs;
use std::path::is_separator;

use maia_base::can;
use maia_config::Command;

use super::{LIVELY, Properties};
use crate::sys;
use crate::tests::Stage;

/// The checksum of "a.txt", which is what `a.txt` has in it.
const SHA: &str = "18b7cb099a9ea3f50ba899b5ba81e0d377a5f3b16f8f6eeb8b3e58cd4692b993";

fn mode(stage: &Stage, name: &str) -> u32 {
    let about = fs::metadata(stage.path(name)).unwrap();
    sys::owned(&about).mode
}

fn open(files: &[&str], chosen: &[&str]) -> Stage {
    let mut stage = Stage::new(files);
    for name in files.iter().filter(|name| !name.ends_with('/')) {
        sys::set_mode(&stage.path(name), 0o644).unwrap();
    }
    stage.select(chosen);
    stage.run(Command::Properties);
    stage
}

#[test]
fn the_facts_of_a_file_and_of_the_folder_when_nothing_is_chosen() {
    let mut stage = open(&["a.txt", "folder/"], &["a.txt"]);
    for words in ["a.txt", "5 B", "Modified", "free of"] {
        assert!(stage.shows(words), "no {words}");
    }
    assert_eq!(stage.shows("0644  -rw-r--r--"), can::PERMISSIONS);
    stage.click("properties/copy");
    let folder = stage.path("");
    assert_eq!(
        stage.copied(),
        folder.to_str().unwrap().trim_end_matches(is_separator)
    );
    stage.click("properties/no");
    stage.press("escape");
    stage.app().tab_mut().choice.clear();
    stage.app().tab_mut().choice.cursor = None;
    stage.run(Command::Properties);
    assert!(stage.shows("1 file, 1 folder"));
}

#[test]
fn rights_change_on_the_disk_only_when_it_is_said() {
    if !can::PERMISSIONS {
        return;
    }
    let mut stage = open(&["a.txt", "b.txt"], &["a.txt", "b.txt"]);
    assert!(stage.shows("2 files"));
    stage.click("properties/group/write");
    stage.click("properties/others/read");
    assert_eq!(mode(&stage, "a.txt"), 0o644);
    // A second click takes it back.
    stage.click("properties/group/write");
    stage.click("properties/yes");
    assert_eq!([mode(&stage, "a.txt"), mode(&stage, "b.txt")], [0o640; 2]);
    stage.click("properties/no");
    stage.run(Command::Undo);
    assert_eq!([mode(&stage, "a.txt"), mode(&stage, "b.txt")], [0o644; 2]);
    stage.run(Command::Redo);
    assert_eq!(mode(&stage, "b.txt"), 0o640);
}

#[test]
fn many_items_are_read_again_once_they_are_changed() {
    if !can::PERMISSIONS {
        return;
    }
    let names: Vec<String> = (0..=LIVELY).map(|at| format!("{at:03}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = open(&names, &names);
    stage.click("properties/others/read");
    stage.click("properties/yes");
    stage.wait_until(|stage| {
        let open = stage.app().dialog_as::<Properties>().unwrap();
        let items = &open.facts.as_ref().unwrap().items;
        items.len() > LIVELY && items.iter().all(|item| item.owned.mode == 0o640)
    });
}

#[test]
fn what_is_in_a_folder_changes_only_when_that_is_wanted() {
    if !can::PERMISSIONS {
        return;
    }
    let mut stage = open(&["folder/a.txt"], &["folder"]);
    let before = mode(&stage, "folder/a.txt");
    stage.click("properties/others/read");
    stage.click("properties/yes");
    assert_eq!(mode(&stage, "folder") & 0o004, 0);
    assert_eq!(mode(&stage, "folder/a.txt"), before);
    stage.click("properties/group/read");
    stage.click("properties/deep");
    stage.click("properties/yes");
    assert_eq!(mode(&stage, "folder/a.txt"), before & !0o040);
    stage.click("properties/no");
    stage.run(Command::Undo);
    assert_eq!(mode(&stage, "folder/a.txt"), before);
}

#[test]
fn a_checksum_is_compared_with_the_one_that_is_pasted() {
    let mut stage = open(&["a.txt"], &["a.txt"]);
    // A system has one of them, or does it without a program.
    stage.lend(&["sha256sum"]);
    stage.tool("shasum", "exec /usr/bin/shasum \"$@\"");
    stage.click("properties/sha");
    assert!(stage.shows(SHA));
    stage.click("properties/copy-sum");
    assert_eq!(stage.copied(), SHA);
    stage.click("properties/sum");
    stage.write("12ab");
    assert!(stage.shows("That is no MD5"));
    stage.press("ctrl a");
    stage.write(&SHA.to_uppercase());
    assert!(stage.shows("It is the same"));
    stage.press("ctrl a");
    stage.write(&SHA.replace('a', "b"));
    assert!(stage.shows("the file is not what it should be"));
}

#[test]
fn what_is_gone_is_said_to_be() {
    let mut stage = Stage::new(&["a.txt"]);
    let gone = stage.path("gone.txt");
    stage
        .window
        .update(move |app, _| app.properties_of(vec![gone]));
    stage.rest();
    assert!(stage.shows("It is no longer there"));
}

#[test]
fn tags_and_programs_open_over_it() {
    let mut stage = open(&["a.txt"], &["a.txt"]);
    stage.click("properties/tags");
    assert!(stage.shows("Tags"));
    stage.press("escape");
    assert!(stage.app().dialog_as::<Properties>().is_some());
    let can_change = stage.window.find("properties/opens").is_some();
    assert_eq!(can_change, can::SET_PROGRAMS);
    if can_change {
        stage.click("properties/opens");
        assert!(stage.app().dialog_as::<Properties>().is_none());
        stage.press("escape");
    }
    assert!(stage.app().dialog_as::<Properties>().is_some());
}
