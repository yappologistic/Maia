//! Quick Look: what Space does in the style of macOS.

use maia_config::Command;
use maia_desktop::appearance::Scheme;

use super::{Stage, styled};
use crate::scenes::manner::put_on_mac;

const FILES: [&str; 5] = ["inner/deep.txt", "a.txt", "b.txt", "c.txt", "odd.bin"];

/// What the panel says it shows, when it is there.
fn shown(stage: &Stage) -> Option<String> {
    let elements = stage.window.elements();
    let is_it = |key: &String| key == "quick";
    let panel = elements
        .iter()
        .find(|el| !el.exiting && el.key.as_ref().is_some_and(is_it))?;
    Some(
        panel
            .label
            .as_ref()?
            .trim_start_matches("Quick Look: ")
            .to_owned(),
    )
}

#[test]
fn space_looks_at_a_file_and_the_arrows_go_on() {
    let mut stage = styled((1000.0, 640.0), &FILES);
    stage.run(Command::ViewTree);
    stage.click(&stage.item("a.txt"));
    assert_eq!(shown(&stage), None);
    stage.press("space");
    stage.rest();
    assert_eq!(shown(&stage).as_deref(), Some("a.txt"));
    stage.sees("a.txt");
    assert!(
        !stage.app().panels.now().inspector,
        "nothing opens beside the list"
    );
    stage.press("down");
    stage.rest();
    assert_eq!(stage.chosen(), ["b.txt"]);
    assert_eq!(shown(&stage).as_deref(), Some("b.txt"));
    // Each way out of it, and none of them changes what is chosen.
    for way in ["space", "escape", "ctrl y"] {
        if shown(&stage).is_none() {
            stage.press("space");
            stage.rest();
        }
        stage.press(way);
        stage.rest();
        assert_eq!(shown(&stage), None, "{way}");
        assert_eq!(stage.chosen(), ["b.txt"], "{way}");
    }
}

#[test]
fn a_press_on_it_stays_on_it() {
    let mut stage = styled((1000.0, 640.0), &FILES);
    stage.run(Command::ViewTree);
    stage.click(&stage.item("a.txt"));
    stage.press("space");
    stage.rest();
    stage.click("quick");
    assert_eq!(stage.chosen(), ["a.txt"]);
    assert_eq!(shown(&stage).as_deref(), Some("a.txt"));
    stage.click("quick/close");
    stage.rest();
    assert_eq!(shown(&stage), None);
}

/// It is never open over something that has to be answered, and nothing is left of it after it.
#[test]
fn it_goes_when_something_else_comes() {
    for come in [Command::Rename, Command::Palette, Command::GoTo] {
        let mut stage = styled((1000.0, 640.0), &FILES);
        stage.run(Command::ViewTree);
        stage.click(&stage.item("a.txt"));
        stage.press("space");
        stage.rest();
        assert!(shown(&stage).is_some());
        stage.run(come);
        stage.rest();
        assert_eq!(shown(&stage), None, "{come:?}");
        let id = stage.app().panels.active();
        assert!(stage.app().inspect.of(id).is_none(), "{come:?}");
    }
}

#[test]
fn a_folder_says_what_is_in_it() {
    let mut stage = styled((1000.0, 640.0), &FILES);
    stage.run(Command::ViewTree);
    stage.click(&stage.item("inner"));
    stage.press("space");
    stage.rest();
    assert_eq!(shown(&stage).as_deref(), Some("inner"));
    stage.sees("1 item");
}

#[test]
fn elsewhere_space_shows_it_beside_the_list() {
    let mut stage = styled((1000.0, 640.0), &FILES);
    stage.run(Command::ViewTree);
    stage.app().settings.mac_style = false;
    stage.app().settings_changed();
    stage.rest();
    stage.click(&stage.item("a.txt"));
    stage.press("space");
    stage.rest();
    assert_eq!(shown(&stage), None);
    assert!(stage.app().panels.now().inspector);
    // With the style on again, the same key does the other thing at once.
    put_on_mac(stage.app(), Scheme::Dark, false);
    stage.rest();
    stage.press("space");
    stage.rest();
    assert_eq!(shown(&stage).as_deref(), Some("a.txt"));
}

/// What is large over the list is what the keys act on, and its button opens that alone.
#[test]
fn what_is_shown_is_what_is_meant() {
    let meant = |stage: &mut Stage| {
        let tab = stage.app().tab();
        tab.paths(tab.meant())
    };
    let mut stage = styled((1000.0, 640.0), &FILES);
    stage.run(Command::ViewTree);
    let (a, c) = (stage.item("a.txt"), stage.item("c.txt"));
    // The keyboard stays at one that was chosen and let go again.
    stage.click(&a);
    stage.hold("ctrl");
    stage.click(&c);
    stage.click(&c);
    stage.hold("");
    stage.rest();
    assert_eq!(stage.chosen(), ["a.txt"]);
    stage.press("space");
    stage.rest();
    assert_eq!(shown(&stage).as_deref(), Some("a.txt"));
    assert_eq!(meant(&mut stage), [stage.path("a.txt")]);
    stage.press("space");
    // Of several it shows the one at the keyboard.
    stage.click(&a);
    stage.press("shift down");
    stage.rest();
    assert_eq!(stage.chosen(), ["a.txt", "b.txt"]);
    stage.press("space");
    stage.rest();
    assert_eq!(shown(&stage).as_deref(), Some("b.txt"));
    stage.app().saved.recents.clear();
    stage.click("quick/open");
    stage.rest();
    assert_eq!(shown(&stage), None);
    let b = stage.path("b.txt");
    assert_eq!(stage.app().saved.recents, [b]);
}

/// From one picture to the next of the same size the panel stays as large as it is, also before the
/// next one was drawn.
#[test]
fn it_keeps_its_size_from_picture_to_picture() {
    let files = ["a.png", "b.png", "c.png"];
    let mut stage = styled((1000.0, 800.0), &files);
    let picture = maia_media::Pixels::new(300, 200, [40, 60, 30, 255].repeat(300 * 200)).unwrap();
    let picture = maia_media::picture::encode_png(&picture, &[]).unwrap();
    for name in files {
        std::fs::write(stage.path(name), &picture).unwrap();
    }
    stage.run(Command::ViewTree);
    stage.click(&stage.item("a.png"));
    stage.press("space");
    stage.rest();
    let [_, _, wide, high] = stage.rect("quick");
    assert!(wide < 400.0 && high < 300.0, "{wide} by {high}");
    for name in ["b.png", "c.png"] {
        stage.strike("down");
        stage.soon(name, |stage| {
            let [_, _, now, tall] = stage.rect("quick");
            assert_eq!([now, tall], [wide, high]);
            shown(stage).as_deref() == Some(name)
        });
        for _ in 0..20 {
            stage.window.frame(1.0 / 60.0);
            let [_, _, now, tall] = stage.rect("quick");
            assert_eq!([now, tall], [wide, high]);
        }
        stage.rest();
    }
}

/// With everything chosen the keyboard is nowhere. It shows the first of them then, and not the folder
/// they are in.
#[test]
fn of_all_that_is_chosen_at_once_the_first_is_shown() {
    let mut stage = styled((1000.0, 640.0), &FILES);
    stage.run(Command::ViewTree);
    stage.run(Command::SelectAll);
    assert_eq!(stage.app().tab().choice.cursor, None);
    let first = stage.chosen()[0].clone();
    stage.press("space");
    stage.rest();
    assert_eq!(shown(&stage), Some(first));
}
