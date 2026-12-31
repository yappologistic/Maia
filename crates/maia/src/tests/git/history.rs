use std::fmt::Write;
use std::path::Path;

use super::*;

const NEWEST: &str = "Read when the ships are due";

fn history(make: fn(&Path, &Tools) -> std::io::Result<()>) -> Stage {
    let mut stage = Stage::harbor(make);
    stage.app().pages.fills = true;
    stage.run(Command::GitHistory);
    stage
}

/// Goes down until the subject of the commit that is read is `subject`.
fn go_down_to(stage: &mut Stage, subject: &str) {
    for _ in 0..30 {
        if read(stage) == subject {
            return;
        }
        stage.press("down");
    }
    panic!("{subject} is not in the list: {}", read(stage));
}

/// The subject of the commit that is read beside the list.
fn read(stage: &Stage) -> String {
    let app = &stage.window.state;
    let reader = crate::git::reader_in(app, app.panels.active());
    let told = reader.and_then(|reader| reader.told());
    told.map(|told| told.subject.clone()).unwrap_or_default()
}

fn head(stage: &Stage) -> String {
    stage.git(&["log", "-1", "--format=%s"])
}

#[test]
fn the_history_opens_in_place_of_the_files_and_closes_again() {
    let mut stage = history(demo::changed);
    for words in [
        "Uncommitted changes",
        "3 staged \u{b7} 4 not staged",
        NEWEST,
        "origin/main",
        "v0.2.0",
        "Ada Lovelace",
        "Parent",
        "1 file changed",
        "ships.rs",
        // The only change of a commit is open from the start.
        "Reads one line of the table.",
    ] {
        assert!(stage.shows(words), "{words}");
    }
    assert_eq!(stage.app().is_on(Command::GitHistory), Some(true));
    stage.run(Command::GitHistory);
    assert!(!stage.shows(NEWEST) && stage.names().contains(&"notes.txt".to_owned()));
    // Escape leaves it too.
    stage.run(Command::GitHistory);
    stage.press("escape");
    assert!(!stage.shows(NEWEST));
}

#[test]
fn keys_go_through_commits_and_their_files() {
    let mut stage = history(demo::clean);
    assert_eq!(read(&stage), NEWEST);
    stage.press("down");
    assert_eq!(read(&stage), "Keep the signs with the other papers");
    stage.press("end");
    stage.press("end");
    assert_eq!(read(&stage), "Open the harbour");
    stage.press("home");
    assert_eq!(read(&stage), NEWEST);
    go_down_to(&mut stage, "Give the tide its range");
    // Into the commit: the first file opens, the next one too.
    stage.press("enter");
    stage.press("enter");
    assert!(stage.shows("The water comes twice in a lunar day"));
    stage.press("]");
    assert!(stage.shows("const RANGE"), "the next file");
    stage.press("[");
    assert!(stage.shows("The water comes twice in a lunar day"));
    // Out again, one step at a time.
    stage.press("left");
    stage.press("down");
    assert_eq!(read(&stage), "Count tides by the lunar day");
}

#[test]
fn a_change_is_shown_large_and_side_by_side() {
    let mut stage = history(demo::clean);
    go_down_to(&mut stage, "Give the tide its range");
    stage.press("enter");
    stage.press("down");
    stage.press("shift enter");
    assert!(stage.shows("const RANGE") && !stage.shows(NEWEST));
    assert!(!stage.app().settings.diff_side);
    tap(&mut stage, "side");
    assert!(stage.app().settings.diff_side, "it is a setting");
    tap(&mut stage, "wrap");
    assert!(stage.shows("const RANGE"));
    stage.press("escape");
    assert!(stage.shows(NEWEST), "the list is back");
}

#[test]
fn a_narrow_panel_has_the_commit_in_place_of_the_list() {
    let mut stage = Stage::harbor_sized((640.0, 480.0), demo::clean);
    stage.run(Command::GitHistory);
    assert!(stage.shows(NEWEST) && !stage.shows("1 file changed"));
    stage.press("enter");
    assert!(stage.shows("1 file changed") && !stage.shows("origin/main"));
    tap(&mut stage, "back");
    assert!(stage.shows("origin/main") && !stage.shows("1 file changed"));
}

#[test]
fn commits_are_searched_as_one_types() {
    let mut stage = history(demo::clean);
    stage.press("ctrl f");
    stage.write("tide");
    until(&mut stage, |stage| stage.shows("4 commits"));
    assert_eq!(read(&stage), "Merge the tides");
    stage.press("enter");
    assert_eq!(read(&stage), "Give the tide its range");
    stage.press("shift enter");
    assert_eq!(read(&stage), "Merge the tides");
    stage.press("down");
    stage.press("f3");
    assert_eq!(read(&stage), "Give the tide its range");
    stage.press("escape");
    assert!(stage.shows(NEWEST), "all commits are listed again");
    assert_eq!(read(&stage), "Give the tide its range", "at the same one");
    // The command goes to the search from the files.
    stage.press("escape");
    stage.run(Command::GitSearch);
    stage.write("volcano");
    until(&mut stage, |stage| stage.shows("No commits"));
}

#[test]
fn one_file_has_a_history_of_its_own() {
    let mut stage = history(demo::clean);
    go_down_to(&mut stage, "Say what the tide does");
    stage.press("enter");
    from_menu(&mut stage, "File History");
    assert!(stage.shows("Give the tide its range") && !stage.shows(NEWEST));
    tap(&mut stage, "whole");
    assert!(stage.shows(NEWEST));
}

#[test]
fn a_file_is_looked_at_as_of_a_commit() {
    let mut stage = history(demo::clean);
    go_down_to(&mut stage, "Count tides by the lunar day");
    stage.press("enter");
    from_menu(&mut stage, "View as of");
    assert!(stage.shows("LUNAR_DAY") && !stage.shows("RANGE"));
    stage.press("escape");
    assert!(stage.shows("Mei Tanaka"));
    // One that a commit deleted is seen as it was before.
    let words = std::fs::read_to_string(stage.path("harbor/README.md")).unwrap();
    stage.git(&["rm", "--quiet", "README.md"]);
    stage.git(&["commit", "--quiet", "-m", "Do without a front page"]);
    stage.press("escape");
    stage.run(Command::Refresh);
    until(&mut stage, |stage| stage.shows("Do without a front page"));
    stage.press("home");
    go_down_to(&mut stage, "Do without a front page");
    stage.press("enter");
    from_menu(&mut stage, "View");
    let first = words.lines().next().unwrap().trim_start_matches("# ");
    until(&mut stage, |stage| stage.shows(first));
}

#[test]
fn a_picture_is_shown_before_and_after() {
    let mut stage = Stage::harbor(demo::clean);
    let pictures: [&[u8]; 2] = [
        include_bytes!("../../../../maia-media/samples/passes.png"),
        include_bytes!("../../../../maia-media/samples/moving.png"),
    ];
    for (picture, words) in pictures.into_iter().zip(["Hang a picture", "Hang another"]) {
        std::fs::write(stage.path("harbor/gate.png"), picture).unwrap();
        stage.git(&["add", "gate.png"]);
        stage.git(&["commit", "--quiet", "-m", words]);
    }
    stage.app().pages.fills = true;
    stage.run(Command::GitHistory);
    // Nobody has to open it to see it.
    go_down_to(&mut stage, "Hang another");
    until(&mut stage, |stage| stage.shows("Before"));
    assert!(stage.shows("After"));
    go_down_to(&mut stage, "Hang a picture");
    until(&mut stage, |stage| stage.shows("Added"));
}

#[test]
fn a_commit_is_picked_reverted_tagged_and_branched_from() {
    let mut stage = history(demo::clean);
    stage.press("menu");
    for off in ["Check Out", "Cherry-Pick", "Reset"] {
        assert!(!offers(&stage, off), "{off} is off at the commit one is at");
    }
    take(&mut stage, "Copy Hash");
    assert_eq!(stage.copied(), stage.git(&["rev-parse", "HEAD"]));
    from_menu(&mut stage, "Revert");
    until(&mut stage, |stage| head(stage).starts_with("Revert"));
    until(&mut stage, |stage| {
        stage.shows("Revert \u{201c}") || stage.shows("Revert \"")
    });
    go_down_to(&mut stage, "Turn the lamp only while it is lit");
    from_menu(&mut stage, "Cherry-Pick onto main");
    until(&mut stage, |stage| {
        head(stage) == "Turn the lamp only while it is lit"
    });
    // The list follows; the one below is another now.
    go_down_to(&mut stage, "Release 0.2.0");
    from_menu(&mut stage, "Create Tag Here");
    stage.write("stable");
    stage.press("enter");
    assert_eq!(
        stage.git(&["log", "-1", "--format=%s", "stable"]),
        "Release 0.2.0"
    );
    // A notice says it before the list has it.
    until(&mut stage, |stage| {
        let all = stage.window.elements();
        all.iter().any(|el| el.text.as_deref() == Some("stable"))
    });
    // It is asked about first, and Return alone does not delete it.
    from_menu(&mut stage, "Delete Tag stable");
    stage.press("enter");
    assert!(!stage.shows("Delete the tag stable?"));
    assert!(stage.git(&["tag"]).starts_with("stable"));
    from_menu(&mut stage, "Delete Tag stable");
    stage.click("confirm/yes");
    until(&mut stage, |stage| stage.git(&["tag"]) == "v0.1.0\nv0.2.0");
    from_menu(&mut stage, "Create Branch Here");
    stage.write("old");
    stage.press("enter");
    assert_eq!(
        stage.git(&["log", "-1", "--format=%s", "old"]),
        "Release 0.2.0"
    );
}

#[test]
fn a_commit_is_checked_out_and_the_branch_put_back_to_it() {
    let mut stage = history(demo::clean);
    go_down_to(&mut stage, "Paint the sign for the night");
    from_menu(&mut stage, "Reset main");
    assert!(stage.shows("Reset main to"));
    // The second Enter of somebody in a hurry moves nothing.
    let before = head(&stage);
    stage.press("enter");
    assert!(!stage.shows("Reset main to"));
    assert_eq!(head(&stage), before);
    from_menu(&mut stage, "Reset main");
    stage.click("reset/branch");
    until(&mut stage, |stage| {
        head(stage) == "Paint the sign for the night"
    });
    assert!(stage.is("harbor/docs/pier/signs.md"), "files are kept");
    stage.git(&["add", "-A"]);
    go_down_to(&mut stage, "Merge the tides");
    from_menu(&mut stage, "Reset main");
    stage.click("reset/files");
    until(&mut stage, |stage| head(stage) == "Merge the tides");
    assert!(!stage.is("harbor/docs/pier/signs.md"), "files went back");
    go_down_to(&mut stage, "Release 0.2.0");
    from_menu(&mut stage, "Check Out");
    until(&mut stage, |stage| {
        stage.git(&["branch", "--show-current"]).is_empty()
    });
}

#[test]
fn a_branch_is_not_put_back_in_place_of_the_one_that_was_named() {
    let mut stage = history(demo::clean);
    go_down_to(&mut stage, "Paint the sign for the night");
    from_menu(&mut stage, "Reset main");
    assert!(stage.shows("Reset main to"));
    // Somebody switches in a terminal before the answer.
    let before = stage.git(&["rev-parse", "main"]);
    stage.git(&["switch", "-q", "-c", "other"]);
    stage.click("reset/branch");
    until(&mut stage, |stage| {
        stage.said().contains("meant for main") || stage.shows("meant for main")
    });
    assert_eq!(
        stage.git(&["rev-parse", "main", "other"]),
        format!("{before}\n{before}")
    );
}

#[test]
fn two_commits_are_compared() {
    let mut stage = history(demo::clean);
    go_down_to(&mut stage, "Give the tide its range");
    from_menu(&mut stage, "Mark");
    stage.press("home");
    from_menu(&mut stage, "Compare with");
    for words in ["Comparison", "They split at", "commits only on", "ships.rs"] {
        assert!(stage.shows(words), "{words}");
    }
    // A commit in it opens, and going back leads to the comparison.
    let commit = stage.git(&["rev-parse", "HEAD"]);
    tap(&mut stage, &format!("of/{commit}"));
    assert_eq!(read(&stage), NEWEST);
    tap(&mut stage, "back");
    assert!(stage.shows("Comparison"));
    stage.press("escape");
    assert!(!stage.shows("Comparison"));
}

#[test]
fn a_history_follows_its_repository() {
    let mut stage = history(demo::clean);
    stage.git(&["commit", "-q", "--allow-empty", "-m", "Made elsewhere"]);
    until(&mut stage, |stage| stage.shows("Made elsewhere"));
    // And is read anew when that is asked for.
    stage.git(&["tag", "quietly"]);
    stage.run(Command::Refresh);
    until(&mut stage, |stage| stage.shows("quietly"));
}

#[test]
fn files_are_opened_shown_and_copied_from_a_commit() {
    let mut stage = history(demo::clean);
    stage.press("enter");
    from_menu(&mut stage, "Copy Path");
    assert_eq!(
        stage.copied(),
        stage.path("harbor/src/ships.rs").to_string_lossy()
    );
    from_menu(&mut stage, "Show in Folder");
    assert_eq!(stage.chosen(), ["ships.rs"]);
}

#[test]
fn an_empty_repository_has_no_commits_to_show() {
    let mut stage = Stage::harbor(|root, tools| {
        std::fs::create_dir_all(root)?;
        demo::git(tools, root, &["init", "-q"], "").map(drop)
    });
    stage.run(Command::GitHistory);
    assert!(stage.shows("No commits yet"));
}

#[test]
fn a_commit_is_shown_from_elsewhere() {
    let mut stage = Stage::harbor(demo::clean);
    let hash = stage.git(&["rev-parse", "v0.1.0"]);
    stage.window.update(|app, tx| app.show_commit(&hash, tx));
    until(&mut stage, |stage| read(stage) == "Say what the tide does");
}

#[test]
fn a_history_beside_the_files_goes_along_within_its_repository() {
    let mut stage = Stage::harbor(demo::changed);
    stage.run(Command::GitHistory);
    assert!(stage.shows(NEWEST) && stage.shows("notes.txt"));
    // A commit comes in place of the commits, and the files stay.
    stage.press("enter");
    assert!(stage.shows("1 file changed") && stage.shows("notes.txt"));
    stage.press("escape");
    // The files have the keyboard, and lead elsewhere in the repository.
    stage.press("tab");
    stage.go("harbor/src");
    assert!(stage.shows("tide.rs") && stage.shows(NEWEST));
    stage.press("shift tab");
    stage.press("ctrl f");
    assert!(
        stage.shows("path:src"),
        "a search begins in the folder shown"
    );
    stage.press("escape");
    stage.go("");
    assert!(!stage.shows(NEWEST));
}

/// A repository of many commits, more than are read at first.
fn long(root: &Path, tools: &Tools) -> std::io::Result<()> {
    demo::clean(root, tools)?;
    let mut all = String::new();
    for n in 1..=600 {
        let from = if n == 1 {
            "from refs/heads/main^0\n"
        } else {
            ""
        };
        let _ = write!(
            all,
            "commit refs/heads/main\ncommitter Ada Lovelace <ada@example.com> {} +0000\n\
             data <<END\nCommit {n}\nEND\n{from}\n",
            1_900_000_000 + n
        );
    }
    demo::git(tools, root, &["fast-import", "--quiet"], &all)?;
    demo::git(tools, root, &["reset", "-q", "--hard", "main"], "").map(drop)
}

#[test]
fn the_keyboard_stays_at_its_commit_when_the_history_is_read_again() {
    let mut stage = history(long);
    stage.press("end");
    until(&mut stage, |stage| !stage.shows("Loading"));
    stage.press("end");
    for _ in 0..200 {
        stage.strike("up");
    }
    stage.rest();
    let at = read(&stage);
    let number: usize = at.trim_start_matches("Commit ").parse().unwrap();
    stage.git(&["tag", "far-down", &format!("main~{}", 600 - number)]);
    stage.run(Command::Refresh);
    until(&mut stage, |stage| {
        let all = stage.window.elements();
        all.iter().any(|el| el.text.as_deref() == Some("far-down"))
    });
    stage.press("menu");
    assert!(offers(&stage, "Delete Tag far-down\u{2026}"));
    stage.press("escape");
    // One that is gone is not waited for.
    stage.press("home");
    stage.git(&["commit", "-q", "--amend", "--allow-empty", "-m", "Another"]);
    stage.run(Command::Refresh);
    until(&mut stage, |stage| stage.shows("Another"));
    stage.press("down");
    stage.press("up");
    assert_eq!(read(&stage), "Another");
}
