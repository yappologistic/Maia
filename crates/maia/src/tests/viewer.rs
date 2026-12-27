//! Pictures over the whole window, the README below a list, and the cards that come out of
//! folders.

use maia_config::Command;

use super::Stage;

const PHOTO: &[u8] = include_bytes!("../../../maia-media/samples/grey.jpg");
const SMALL: &[u8] = include_bytes!("../../../maia-media/samples/passes.png");

/// A window with three pictures and a text between them, looking at the second picture.
fn viewing() -> Stage {
    let mut stage = Stage::new(&["b.txt"]);
    for name in ["a.jpg", "c.jpg"] {
        std::fs::write(stage.path(name), PHOTO).unwrap();
    }
    std::fs::write(stage.path("d.png"), SMALL).unwrap();
    stage.run(Command::Refresh);
    stage.choose("c.jpg");
    stage.run(Command::ViewPictures);
    assert!(stage.shows("2 / 3"));
    stage
}

fn is_open(stage: &mut Stage) -> bool {
    stage.app().is_viewing()
}

#[test]
fn the_pictures_of_a_list_are_gone_through() {
    let mut stage = viewing();
    stage.press("right");
    assert!(stage.shows("3 / 3") && stage.shows("d.png"));
    stage.press("right");
    assert!(stage.shows("3 / 3"), "it stops at the end");
    stage.press("home");
    assert!(stage.shows("1 / 3"));
    // The small ones come for the pointer.
    let (x, y) = stage.at("viewer/strip");
    stage.window.pointer_move(x, y);
    stage.rest();
    stage.click("viewer/small/2");
    assert!(stage.shows("3 / 3"));
    // Also when nothing was over the picture any more, and with one movement.
    stage.window.pointer_move(x, y / 2.0);
    leave_alone(&mut stage);
    stage.window.pointer_move(x, y);
    stage.rest();
    stage.click("viewer/small/1");
    assert!(stage.shows("2 / 3"));
    stage.click("viewer/small/2");
    let back = stage.called("button", "Previous picture");
    stage.click(&back);
    assert!(stage.shows("2 / 3"));
    stage.press("home");
    stage.press("escape");
    assert!(!is_open(&mut stage));
    assert_eq!(stage.chosen(), ["a.jpg"], "the list is at the last one");
}

/// Nobody does anything until what lies over the picture is gone.
fn leave_alone(stage: &mut Stage) {
    std::thread::sleep(std::time::Duration::from_millis(2100));
    stage.rest();
}

#[test]
fn a_button_stays_under_the_pointer() {
    let mut stage = viewing();
    stage.press("home");
    let on = stage.called("button", "Next picture");
    stage.click(&on);
    assert!(stage.shows("2 / 3"));
    leave_alone(&mut stage);
    // Pressed again without a movement.
    let (x, y) = stage.at(&on);
    stage.window.pointer_down(x, y);
    stage.window.pointer_up(x, y);
    stage.rest();
    assert!(stage.shows("3 / 3"));
}

#[test]
fn the_row_comes_also_where_the_line_between_two_pictures_is() {
    let mut stage = viewing();
    stage.press("w");
    stage.press("right");
    for _ in 0..12 {
        stage.press("plus");
    }
    assert!(stage.shows("3 / 3"));
    leave_alone(&mut stage);
    let (x, _) = stage.at("viewer/line");
    let (_, y) = stage.at("viewer/strip");
    stage.window.pointer_move(x, y);
    stage.rest();
    stage.window.pointer_down(x, y);
    stage.window.pointer_up(x, y);
    stage.rest();
    assert!(stage.shows("2 / 3"), "the one in the middle is there");
}

#[test]
fn a_key_brings_the_whole_picture_at_once() {
    let mut stage = viewing();
    stage.press("escape");
    // The first frame draws what the key did. In a second one nothing goes on.
    let mut is_done = |keys: &str| {
        stage.strike(keys);
        stage.window.frame(super::FRAME);
        !stage.window.frame(super::FRAME)
    };
    assert!(is_done("f3"), "opening");
    assert!(is_done("right"), "the next one");
    assert!(is_done("escape"), "closing");
    assert!(is_done("ctrl i"), "the preview");
    assert!(is_done("ctrl i"), "and closing that");
}

#[test]
fn a_list_without_pictures_says_so() {
    let mut stage = Stage::new(&["b.txt"]);
    stage.run(Command::ViewPictures);
    assert!(!is_open(&mut stage) && stage.shows("No pictures here"));
}

#[test]
fn escape_goes_back_one_step_at_a_time() {
    let mut stage = viewing();
    stage.press("space");
    let stop = "Stop the slideshow";
    assert!(stage.labels("button").iter().any(|label| label == stop));
    stage.press("escape");
    assert!(is_open(&mut stage));
    assert!(!stage.labels("button").iter().any(|label| label == stop));
    stage.press("c");
    stage.press("right");
    let names = |stage: &Stage| {
        let elements = stage.window.elements();
        let is_name = |text: &&String| ["a.jpg", "c.jpg", "d.png"].contains(&text.as_str());
        let shown = elements.iter().filter(|el| !el.exiting);
        shown
            .filter_map(|el| el.text.as_ref())
            .filter(is_name)
            .count()
    };
    assert!(
        stage
            .labels("button")
            .iter()
            .any(|label| label == "Compare over")
    );
    let both = names(&stage);
    stage.press("w");
    assert_eq!(stage.labels("slider"), ["Line between the pictures"]);
    stage.press("escape");
    assert!(is_open(&mut stage) && names(&stage) < both);
    stage.press("escape");
    assert!(!is_open(&mut stage));
}

#[test]
fn a_picture_goes_to_the_trash_and_comes_back() {
    let mut stage = viewing();
    stage.press("ctrl z");
    assert!(stage.shows("Nothing to undo here"));
    stage.press("delete");
    stage.comes_to("the picture is gone", |stage| !stage.is("c.jpg"));
    assert!(stage.shows("2 / 2") && stage.shows("d.png"));
    stage.press("ctrl z");
    stage.comes_to("it is back", |stage| {
        stage.is("c.jpg") && stage.shows("2 / 3")
    });
    assert!(is_open(&mut stage));
}

#[test]
fn a_label_is_put_on_and_taken_off() {
    let mut stage = viewing();
    let path = stage.path("c.jpg");
    let tags = |stage: &Stage| {
        stage
            .window
            .state
            .engines
            .tags
            .of(&path)
            .unwrap_or_default()
    };
    stage.press("ctrl 1");
    if !maia_testkit::has(maia_testkit::TAGS, !stage.shows("can't")) {
        return;
    }
    stage.comes_to("it is red", |stage| tags(stage) == ["Red"]);
    stage.press("ctrl 1");
    stage.comes_to("it has no label", |stage| tags(stage).is_empty());
}

#[test]
fn turning_needs_a_program_and_says_so() {
    let mut stage = viewing();
    stage.press("r");
    assert!(stage.shows("Changing pictures needs ImageMagick"));
}

#[test]
fn a_picture_is_turned_where_it_is() {
    let mut stage = viewing();
    if !stage.lend_magick() {
        return;
    }
    stage.press("l");
    let size = |stage: &Stage| {
        let bytes = std::fs::read(stage.path("c.jpg")).unwrap();
        maia_media::picture::decode(&bytes, 4096).unwrap().size
    };
    let before = maia_media::picture::decode(PHOTO, 4096).unwrap().size;
    stage.comes_to("it is turned", |stage| {
        size(stage) == [before[1], before[0]]
    });
    stage.press("ctrl z");
    stage.comes_to("it is as before", |stage| size(stage) == before);
}

#[test]
fn a_picture_that_is_opened_shows_here_when_that_is_wanted() {
    let mut stage = Stage::new(&[]);
    std::fs::write(stage.path("a.jpg"), PHOTO).unwrap();
    stage.run(Command::Refresh);
    stage.app().settings.picture_viewer = true;
    stage.choose("a.jpg");
    stage.press("enter");
    assert!(is_open(&mut stage));
}

#[test]
fn a_readme_stands_below_its_folder() {
    let mut stage = Stage::new(&["a.txt", "inside/b.txt"]);
    stage.put("ReadMe.md", b"# Lamp\n\nIt is *warm*.\n");
    stage.sees("Lamp");
    stage.put("ReadMe.md", b"# Another lamp\n");
    stage.sees("Another lamp");
    stage.run(Command::ToggleReadme);
    assert!(!stage.shows("Another lamp"));
    stage.run(Command::ToggleReadme);
    stage.sees("Another lamp");
    let hide = stage.called("button", "Hide this folder's README");
    stage.click(&hide);
    assert!(!stage.shows("Another lamp"));
    assert!(stage.app().settings.show_readme, "others still show theirs");
    // The next window knows it too, until all of them are asked for again.
    let home = stage.path("");
    assert_eq!(stage.app().saved.readme_hidden, [home.join("")]);
    stage.go("inside");
    stage.go("");
    assert!(!stage.shows("Another lamp"));
    stage.run(Command::ToggleReadme);
    assert_eq!(stage.app().saved.readme_hidden.len(), 1);
    stage.run(Command::ToggleReadme);
    stage.sees("Another lamp");
    assert_eq!(
        stage.app().saved.readme_hidden,
        [] as [std::path::PathBuf; 0]
    );
}

#[test]
fn a_readme_that_is_previewed_is_not_there_twice() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.put("README.md", b"# Lamp\n");
    stage.sees("Lamp");
    stage.choose("README.md");
    stage.press("space");
    assert!(stage.shows("Lamp") && stage.count("readme/") == 0);
    stage.choose("a.txt");
    assert!(stage.shows("Lamp") && stage.count("readme/") > 0);
}

#[test]
fn a_readme_is_not_shown_twice() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.put("README.md", b"# Lamp\n");
    stage.sees("Lamp");
    let high = |stage: &Stage| {
        let all = stage.window.elements();
        let card = all
            .iter()
            .find(|el| el.label.as_deref() == Some("README of this folder"));
        card.map(|el| el.rect[3])
    };
    assert!(high(&stage).unwrap() < 100.0, "no higher than its one line");
    stage.choose("README.md");
    stage.run(Command::ToggleInspector);
    assert_eq!(high(&stage), None);
    stage.choose("a.txt");
    assert!(high(&stage).is_some());
}

#[test]
fn an_empty_readme_takes_no_room() {
    let mut stage = Stage::new(&[]);
    stage.put("README", b" \n");
    assert_eq!(stage.count("readme/"), 0);
}

#[test]
fn cards_come_out_of_a_folder_with_pictures() {
    let mut stage = Stage::new(&["album/", "empty/"]);
    for name in ["album/1.jpg", "album/2.jpg"] {
        std::fs::write(stage.path(name), PHOTO).unwrap();
    }
    stage.zoom_to(3);
    let empty = stage.item("empty");
    stage.hover(&empty, 0.8);
    assert_eq!(stage.count("hand/"), 0);
    let album = stage.item("album");
    stage.hover(&album, 0.1);
    std::thread::sleep(std::time::Duration::from_millis(500));
    stage.comes_to("two cards", |stage| stage.count("hand/") == 2);
    stage.hover(&empty, 0.1);
    stage.comes_to("no cards", |stage| stage.count("hand/") == 0);
}

#[test]
fn the_viewer_fills_the_window_whatever_its_size() {
    for size in [(1280.0, 800.0), (420.0, 320.0)] {
        let mut stage = Stage::sized(size, &[]);
        for name in ["a.jpg", "b.jpg"] {
            std::fs::write(stage.path(name), PHOTO).unwrap();
        }
        stage.run(Command::Refresh);
        stage.run(Command::ViewPictures);
        let rect = |key: &str| {
            let elements = stage.window.elements();
            let is_it = |el: &&rune::runtime::ElementInfo| el.key.as_deref() == Some(key);
            elements.iter().find(is_it).unwrap().rect
        };
        for key in ["viewer", "viewer/stage", "current"] {
            assert_eq!(rect(key), [0.0, 0.0, size.0, size.1], "{key} at {size:?}");
        }
        // What lies over the picture is inside the window.
        for key in ["viewer/name", "viewer/buttons", "viewer/strip"] {
            let [x, y, wide, high] = rect(key);
            let is_in = x >= 0.0 && y >= 0.0 && x + wide <= size.0 && y + high <= size.1;
            assert!(is_in, "{key} at {size:?}: {x} {y} {wide} {high}");
        }
    }
}

#[test]
fn the_buttons_of_the_window_do_not_lie_over_those_of_the_viewer() {
    let mut stage = viewing();
    let has_them = |stage: &Stage| {
        let asked = stage.window.titlebar_set().titlebar;
        asked.is_none_or(|titlebar| titlebar.has_controls())
    };
    assert!(!has_them(&stage));
    let close = stage.called("button", "Close");
    stage.click(&close);
    assert!(!is_open(&mut stage) && has_them(&stage));
}

#[test]
fn what_lies_over_a_picture_goes_without_a_trace() {
    let mut stage = viewing();
    stage.press("left");
    let strength = |stage: &Stage| {
        let elements = stage.window.elements();
        let is_it = |el: &&rune::runtime::ElementInfo| el.key.as_deref() == Some("viewer/over");
        elements.iter().find(is_it).unwrap().opacity
    };
    assert_eq!(strength(&stage), 1.0);
    // The window draws only when it is told to, as it does on a screen.
    stage.comes_to("nothing over it", |stage| strength(stage) == 0.0);
}

#[test]
fn each_of_two_compared_pictures_has_its_name_once() {
    let mut stage = viewing();
    stage.press("w");
    stage.press("right");
    for name in ["c.jpg", "d.png"] {
        let all = stage.window.elements();
        let over = all.iter().filter(|el| el.path.contains("viewer"));
        let over = over.filter(|el| el.text.as_deref() == Some(name));
        assert_eq!(over.count(), 1, "{name}");
    }
    assert!(stage.shows("3 / 3"));
}

#[test]
fn what_is_said_stands_in_the_middle_above_the_small_pictures() {
    let mut stage = viewing();
    stage.window.update(|app, _| app.notices.say("Hello"));
    stage.rest();
    let id = stage.app().notices.all()[0].id;
    let (x, y) = stage.at(&format!("notice/{id}"));
    let (middle, row) = stage.at("viewer/strip");
    assert!((x - middle).abs() < 1.0, "{x} is not {middle}");
    assert!(y + 60.0 < row, "{y} is too close to {row}");
}
