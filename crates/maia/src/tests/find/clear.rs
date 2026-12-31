//! What makes room. Nothing goes that was not checked, and nothing that is no longer what it was.

use maia_base::the_bin;

use super::*;

const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";

/// Waits until the builds are found and in their order, the largest first.
fn found(stage: &mut Stage) {
    stage.sees("2 folders, 14.1 KB");
    let one = from_slashes(b"one/target");
    stage.comes_to("the largest first", |stage| {
        let elements = stage.window.elements();
        let mut texts = elements.iter().filter_map(|el| el.text.as_deref());
        texts.find(|text| text.ends_with("target")) == one.to_str()
    });
}

/// Two projects with their builds.
fn builds() -> Stage {
    let mut stage = Stage::new(&["one/Cargo.toml", "two/Cargo.toml", "two/src/main.rs"]);
    with_texts(
        &mut stage,
        &[
            ("one/target/CACHEDIR.TAG", TAG),
            ("one/target/debug/one", &"1".repeat(9_000)),
            ("two/target/CACHEDIR.TAG", TAG),
            ("two/target/debug/two", &"2".repeat(5_000)),
        ],
    );
    stage
}

#[test]
fn only_the_checked_builds_go_to_the_trash() {
    let mut stage = builds();
    stage.run(Command::CleanBuilds);
    found(&mut stage);
    stage.press("space");
    stage.press("enter");
    stage.sees(concat!("Move 1 folder (9.0 KB) to ", the_bin!(), "?"));
    // One that comes at once, as with a key that is held, is no answer.
    stage.press("escape");
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    stage.window.key(enter.clone());
    stage.window.key(enter);
    stage.rest();
    assert!(stage.is("one/target"), "it asks first");
    confirm(&mut stage);
    stage.comes_to("it is gone", |stage| !stage.is("one/target"));
    assert!(stage.is("two/target/debug/two") && stage.is("one/Cargo.toml"));
    stage.run(Command::Undo);
    stage.comes_to("it is back", |stage| stage.is("one/target/debug/one"));
}

#[test]
fn the_builds_of_the_whole_home_folder_can_be_deleted_for_good() {
    let mut stage = builds();
    let id = stage.app().panels.active();
    let below = stage.path("two/src");
    stage
        .window
        .update(|app, _| app.go(id, crate::tab::Moment::new(below.clone())));
    stage.run(Command::CleanBuildsHome);
    stage.sees("2 folders");
    stage.press("ctrl a");
    stage.press("shift delete");
    stage.sees("for good?");
    assert!(stage.is("one/target") && stage.is("two/target"));
    confirm_for_good(&mut stage, "builds");
    stage.comes_to("both are gone", |stage| {
        !stage.is("one/target") && !stage.is("two/target")
    });
    assert!(stage.is("two/src/main.rs"));
    assert_eq!(stage.trashed(), 0);
}

/// Where what goes doesn't come back, Return is Cancel, and that is seen. The keyboard gets to the
/// other button and presses it all the same, and is back in the list when the question is gone.
#[test]
fn return_deletes_no_builds_for_good_and_frees_no_room() {
    for is_windows in [false, true] {
        for (command, there, ask) in [
            (Command::CleanBuilds, "2 folders, ", "shift delete"),
            (Command::FreeUpSpace, "chosen of", "delete"),
        ] {
            let mut stage = builds();
            if is_windows {
                let scheme = maia_desktop::appearance::Scheme::Light;
                crate::scenes::manner::put_on(stage.app(), scheme, [0.0, 0.47, 0.83]);
            }
            stage.run(command);
            stage.sees(there);
            if command == Command::CleanBuilds {
                stage.press("ctrl a");
            }
            let page = format!("{}/space", stage.app().panels.active());
            let key = if command == Command::CleanBuilds {
                "builds"
            } else {
                &*page
            };
            let (yes, no) = (format!("{key}/yes"), format!("{key}/no"));
            let what = format!("{command:?}, Windows: {is_windows}");
            for answer in ["enter", "escape", "click"] {
                stage.press(ask);
                stage.pause();
                assert!(stage.shows("?") && stage.is_ringed(&no), "{answer} {what}");
                assert!(!stage.is_ringed(&yes), "{answer} {what}");
                if answer == "click" {
                    stage.click(&no);
                } else {
                    stage.press(answer);
                }
                assert!(stage.finds(&no).is_none(), "{answer} {what}");
            }
            // The keys that asked are no answer either.
            stage.press(ask);
            stage.pause();
            stage.press(ask);
            stage.pause();
            assert!(stage.finds(&no).is_some(), "{what}");
            assert!(stage.is("one/target") && stage.is("two/target"), "{what}");
            stage.press(if is_windows { "shift tab" } else { "tab" });
            assert!(stage.is_ringed(&yes) && !stage.is_ringed(&no), "{what}");
            stage.press("enter");
            stage.comes_to("both are gone", |stage| {
                !stage.is("one/target") && !stage.is("two/target")
            });
        }
    }
}

#[test]
fn a_double_click_on_what_asks_leaves_the_question_there() {
    for is_windows in [false, true] {
        let mut stage = builds();
        if is_windows {
            let scheme = maia_desktop::appearance::Scheme::Light;
            crate::scenes::manner::put_on(stage.app(), scheme, [0.0, 0.47, 0.83]);
        }
        stage.run(Command::CleanBuilds);
        stage.sees("2 folders, ");
        stage.press("ctrl a");
        for button in ["builds/delete", "builds/trash"] {
            let at = stage.at(button);
            stage.double_click(at);
            assert!(stage.shows("makes them again."), "{button} {is_windows}");
            // Read, it can be taken back by its button, wherever that is.
            stage.pause();
            stage.click("builds/no");
            assert!(!stage.shows("makes them again."), "{button} {is_windows}");
        }
        assert!(stage.is("one/target") && stage.is("two/target"));
    }
}

#[test]
fn a_folder_that_is_no_build_any_more_stays() {
    let mut stage = builds();
    stage.run(Command::CleanBuilds);
    stage.sees("2 folders, ");
    stage.press("ctrl a");
    stage.press("enter");
    // While it asks, someone puts something else in its place.
    std::fs::remove_file(stage.path("one/target/CACHEDIR.TAG")).unwrap();
    std::fs::remove_file(stage.path("one/Cargo.toml")).unwrap();
    confirm(&mut stage);
    stage.comes_to("the other is gone", |stage| !stage.is("two/target"));
    assert!(stage.is("one/target/debug/one"));
    stage.sees("Left 1 folder alone");
}

/// Three copies of one text and two of another.
fn copies() -> Stage {
    let mut stage = Stage::new(&["alone.txt"]);
    let (one, two) = ("the same\n".repeat(900), "another\n".repeat(500));
    with_texts(
        &mut stage,
        &[
            ("a/first.txt", &one),
            ("b/second.txt", &one),
            ("c/third.txt", &one),
            ("a/x.txt", &two),
            ("b/y.txt", &two),
        ],
    );
    for (name, days) in [
        ("a/first.txt", 9),
        ("b/second.txt", 5),
        ("c/third.txt", 4),
        ("a/x.txt", 9),
        ("b/y.txt", 5),
    ] {
        let file = std::fs::File::options()
            .write(true)
            .open(stage.path(name))
            .unwrap();
        file.set_modified(SystemTime::now() - Duration::from_hours(days * 24))
            .unwrap();
    }
    stage
}

#[test]
fn only_the_checked_copies_go() {
    let mut stage = copies();
    stage.run(Command::FindDuplicates);
    stage.sees("2 sets of duplicates");
    stage.press("down");
    stage.press("space");
    stage.press("enter");
    stage.sees(concat!("to ", the_bin!(), "?"));
    assert!(stage.is("b/second.txt"));
    confirm(&mut stage);
    stage.comes_to("it is gone", |stage| !stage.is("b/second.txt"));
    for name in [
        "a/first.txt",
        "c/third.txt",
        "a/x.txt",
        "b/y.txt",
        "alone.txt",
    ] {
        assert!(stage.is(name), "{name}");
    }
}

#[test]
fn the_oldest_of_each_stays_when_the_extras_go() {
    let mut stage = copies();
    stage.run(Command::FindDuplicates);
    stage.sees("2 sets of duplicates");
    stage.press("ctrl a");
    stage.press("enter");
    // One is written to after it was found: it is no copy any more.
    std::fs::write(stage.path("b/y.txt"), "something new").unwrap();
    confirm(&mut stage);
    stage.comes_to("the extras are gone", |stage| {
        !stage.is("b/second.txt") && !stage.is("c/third.txt")
    });
    assert!(stage.is("a/first.txt") && stage.is("a/x.txt"));
    assert!(stage.is("b/y.txt"), "it changed since");
}

#[test]
fn a_set_is_never_emptied() {
    let mut stage = copies();
    stage.run(Command::FindDuplicates);
    stage.sees("2 sets of duplicates");
    for _ in 0..3 {
        stage.press("space");
        stage.press("down");
    }
    stage.press("enter");
    assert!(!stage.shows(concat!("to ", the_bin!(), "?")));
    confirm(&mut stage);
    assert!(stage.is("a/first.txt") && stage.is("b/second.txt") && stage.is("c/third.txt"));
}

#[test]
fn the_space_of_a_folder_is_looked_through_and_cleared() {
    let mut stage = Stage::new(&["small.txt"]);
    with_texts(
        &mut stage,
        &[
            ("large/one.bin", &"1".repeat(30_000)),
            ("large/two.bin", &"2".repeat(20_000)),
            ("some.bin", &"3".repeat(10_000)),
        ],
    );
    stage.run(Command::SpaceUsed);
    stage.sees("3 items, 60.0 KB");
    stage.press("enter");
    stage.sees("2 items, 50.0 KB");
    stage.press("backspace");
    stage.sees("3 items, 60.0 KB");
    stage.press("backspace");
    stage.sees("it goes no higher");
    stage.press("down");
    stage.press("space");
    stage.sees("1 checked, 10.0 KB");
    stage.press("delete");
    stage.sees(concat!("Move 1 item (10.0 KB) to ", the_bin!(), "?"));
    assert!(stage.is("some.bin"));
    stage.press("escape");
    assert!(stage.is("some.bin") && stage.app().tab().page.is_some());
    stage.press("delete");
    confirm(&mut stage);
    stage.comes_to("it is gone", |stage| !stage.is("some.bin"));
    assert!(stage.is("large/one.bin") && stage.is("small.txt"));
    // The same as blocks, which are pressed.
    stage.press("tab");
    let id = stage.app().panels.active();
    stage.sees("large");
    stage.click(&format!("{id}/block/0"));
    stage.sees("one.bin");
    stage.press("escape");
    assert!(stage.app().tab().page.is_none());
}

/// A point on the ring of `side` points, `turn` of the way round from its top.
fn on_ring(stage: &Stage, id: crate::panels::Id, turn: f32) -> (f32, f32) {
    let [left, top, side, _] = stage.rect(&format!("{id}/ring"));
    let (far, angle) = (side / 2.0 - 12.0, turn * std::f32::consts::TAU);
    let (x, y) = (left + side / 2.0, top + side / 2.0);
    (x + far * angle.sin(), y - far * angle.cos())
}

#[test]
fn the_ring_says_what_is_pointed_at_and_the_map_is_there_the_next_time() {
    let mut stage = Stage::sized((1200.0, 800.0), &[]);
    let small = "s".repeat(800);
    with_texts(
        &mut stage,
        &[
            ("large/one.bin", &"1".repeat(50_000)),
            ("some.bin", &"3".repeat(10_000)),
            ("a", &small),
            ("b", &small),
            ("c", &small),
        ],
    );
    stage.run(Command::SpaceUsed);
    stage.sees("5 items, 62.4 KB");
    let id = stage.app().panels.active();
    assert!(!stage.shows("smaller items"));
    let (x, y) = on_ring(&stage, id, 0.98);
    stage.window.pointer_move(x, y);
    stage.rest();
    stage.sees("3 smaller items");
    let (x, y) = stage.at("space/list/0");
    stage.window.pointer_move(x, y);
    stage.rest();
    assert!(!stage.shows("smaller items"));
    // One that has no slice of its own points at the one it is in, from the keyboard too.
    stage.press("end");
    stage.window.pointer_move(2.0, 2.0);
    stage.rest();
    stage.sees("3 smaller items");
    let there = on_ring(&stage, id, 0.3);
    stage.window.pointer_move(there.0, there.1);
    stage.window.pointer_down(there.0, there.1);
    stage.window.pointer_up(there.0, there.1);
    stage.rest();
    stage.sees("one.bin");
    stage.press("tab");
    stage.press("escape");
    stage.run(Command::SpaceUsed);
    stage.sees("5 items, 62.4 KB");
    assert!(stage.window.find(&format!("{id}/map")).is_some());
}

#[test]
fn room_is_freed_of_what_is_chosen_and_of_nothing_else() {
    let mut stage = builds();
    let old = stage.path("old.txt");
    std::fs::write(&old, "thrown away").unwrap();
    stage.app().engines.around.bin.put(&old).unwrap();
    with_texts(
        &mut stage,
        &[
            ("web/package.json", "{}"),
            ("web/node_modules/vite/index.js", "code"),
        ],
    );
    stage.run(Command::FreeUpSpace);
    stage.sees("chosen of");
    // Builds are chosen from the start. One of them is taken off again.
    stage.sees("Build output");
    assert!(stage.shows("Installed packages"));
    stage.press("home");
    stage.press("right");
    stage.press("down");
    stage.press("down");
    stage.press("space");
    stage.press("delete");
    stage.sees("for good?");
    stage.press("escape");
    // Pressed twice at once, nobody has read what is asked; held, nobody has answered.
    stage.strike("delete");
    stage.strike("delete");
    stage.rest();
    assert!(stage.shows("for good?"));
    stage.press("escape");
    stage.keep_down("delete", 60);
    assert!(stage.shows("for good?"));
    stage.press("escape");
    assert!(stage.is("one/target") && stage.is("two/target"));
    stage.press("delete");
    let page = format!("{}/space", stage.app().panels.active());
    confirm_for_good(&mut stage, &page);
    stage.comes_to("the first is gone", |stage| !stage.is("one/target"));
    stage.sees("Freed 9.0 KB");
    assert!(stage.is("two/target/debug/two") && stage.is("one/Cargo.toml"));
    assert!(stage.is("web/node_modules/vite/index.js"));
    assert_eq!(stage.trashed(), 1, "the trash was not chosen");
}

#[test]
fn copies_are_looked_for_from_free_up_space() {
    let mut stage = copies();
    stage.run(Command::FreeUpSpace);
    stage.sees("Duplicate files");
    stage.press("end");
    stage.press("enter");
    stage.sees("2 sets of duplicates");
}

#[test]
fn what_was_counted_before_is_still_known() {
    let mut stage = Stage::new(&[]);
    with_texts(&mut stage, &[("large.bin", &"1".repeat(100_000))]);
    let at = maia_base::time::now() - 3 * 86_400;
    let before = maia_find::growth::Reading {
        day: maia_base::time::local_day(at),
        at,
        folder: stage.app().tab().path.clone(),
        sizes: [("large.bin".into(), 1000)].into(),
    };
    // The name that 0.7 gave the file.
    let book = stage.app().engines.around.data.join("space-readings");
    maia_find::growth::note(&book, &before).unwrap();
    stage.run(Command::SpaceUsed);
    stage.sees(&format!("By Change since {}", before.label()));
}
