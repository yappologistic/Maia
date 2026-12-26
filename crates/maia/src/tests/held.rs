//! Keys that are held down: what goes on, and what happens once for each press.

use maia_base::the_bin;
use maia_config::Command;

use super::Stage;

const PHOTO: &[u8] = include_bytes!("../../../maia-media/samples/grey.jpg");

#[test]
fn a_held_key_does_one_thing_to_a_file() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt", "d.txt"]);
    stage.select(&["a.txt"]);
    stage.keep_down("delete", 40);
    stage.comes_to("one is gone", |stage| !stage.is("a.txt"));
    assert_eq!(stage.names(), ["b.txt", "c.txt", "d.txt"]);
    stage.run(Command::Undo);
    stage.comes_to("it is back", |stage| stage.is("a.txt"));
    stage.select(&["a.txt"]);
    stage.keep_down("ctrl shift d", 10);
    assert_eq!(stage.names().len(), 5, "one copy");
}

#[test]
fn a_held_delete_takes_one_picture_in_the_viewer() {
    let mut stage = Stage::new(&[]);
    for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"] {
        std::fs::write(stage.path(name), PHOTO).unwrap();
    }
    stage.run(Command::Refresh);
    stage.choose("b.jpg");
    stage.run(Command::ViewPictures);
    stage.keep_down("delete", 40);
    stage.comes_to("it is gone", |stage| !stage.is("b.jpg"));
    assert!(stage.shows("/ 3"));
    assert!(stage.is("a.jpg") && stage.is("c.jpg") && stage.is("d.jpg"));
    // One may still go along them.
    stage.press("home");
    stage.keep_down("right", 5);
    assert!(stage.shows("3 / 3"));
}

#[test]
fn a_held_return_is_no_yes() {
    let mut stage = Stage::new(&["one/Cargo.toml"]);
    std::fs::create_dir_all(stage.path("one/target/debug")).unwrap();
    std::fs::write(
        stage.path("one/target/CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .unwrap();
    std::fs::write(stage.path("one/target/debug/one"), "1".repeat(9_000)).unwrap();
    stage.run(Command::CleanBuilds);
    stage.sees("1 folder");
    stage.press("ctrl a");
    // Two seconds, which is long after the question could have been read.
    stage.keep_down("enter", 60);
    assert!(stage.shows(concat!("to ", the_bin!(), "?")));
    assert!(stage.is("one/target/debug/one"));
    stage.press("enter");
    stage.comes_to("it is gone", |stage| !stage.is("one/target"));
}

#[test]
fn a_held_key_closes_one_tab_and_goes_through_all() {
    let mut stage = Stage::new(&["sub/below/end.txt", "a.txt", "b.txt", "c.txt"]);
    for _ in 0..3 {
        stage.press("ctrl t");
    }
    let tabs = |stage: &mut Stage| stage.app().panels.now().tabs().len();
    assert_eq!(tabs(&mut stage), 4);
    stage.keep_down("ctrl w", 20);
    assert_eq!(tabs(&mut stage), 3);
    let front = stage.app().panels.now().front();
    stage.keep_down("control tab", 1);
    assert_eq!(stage.app().panels.now().front(), (front + 2) % 3);
    stage.go("sub/below");
    stage.keep_down("alt up", 1);
    let here = stage.path("");
    let here = here.components().as_path().to_path_buf();
    assert_eq!(stage.app().tab().path, here);
    stage.press("home");
    stage.keep_down("down", 2);
    assert_eq!(stage.chosen(), ["c.txt"]);
}

#[test]
fn a_held_letter_writes_on_in_a_field() {
    let mut stage = Stage::new(&["a.txt", "aaaa.txt"]);
    stage.press("ctrl f");
    stage.keep_down("a", 3);
    assert_eq!(stage.app().tab().filter.text, "aaaa");
    assert_eq!(stage.names(), ["aaaa.txt"]);
    stage.keep_down("backspace", 3);
    assert_eq!(stage.app().tab().filter.text, "");
}
