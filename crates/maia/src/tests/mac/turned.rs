//! The style turned on and off while somebody is in the middle of something: a file of settings that
//! another computer wrote, or the desktop, does that without a hand on this window.

use maia_config::Command;
use maia_desktop::appearance::Scheme;

use super::{Stage, styled};
use crate::scenes::manner::put_on_mac;
use crate::tests::FRAME;

/// Turns the style on or off, as the switch in Options does.
fn turn(stage: &mut Stage, on: bool) {
    if on {
        put_on_mac(stage.app(), Scheme::Light, false);
    } else {
        let app = stage.app();
        app.settings.mac_style = false;
        app.settings_changed();
        app.poll_appearance();
    }
    assert_eq!(stage.app().look.is_mac(), on);
    for _ in 0..3 {
        stage.window.frame(FRAME);
    }
}

#[test]
fn what_is_being_typed_goes_on() {
    for on in [true, false] {
        let mut stage = styled((900.0, 560.0), &["first.txt", "second.txt"]);
        turn(&mut stage, !on);
        stage.select(&["first.txt"]);
        stage.run(Command::Rename);
        stage.write("th");
        turn(&mut stage, on);
        stage.write("ird");
        stage.press("enter");
        stage.comes_to("the new name", |stage| stage.is("third.txt"));
        assert!(stage.is("second.txt") && !stage.is("first.txt"));
    }
}

#[test]
fn a_filter_goes_on() {
    for on in [true, false] {
        let mut stage = styled((900.0, 560.0), &["first.txt", "second.txt", "secret.txt"]);
        turn(&mut stage, !on);
        stage.run(Command::FocusFilter);
        stage.write("se");
        turn(&mut stage, on);
        stage.write("cr");
        stage.comes_to("the one left", |stage| stage.names() == ["secret.txt"]);
    }
}

#[test]
fn what_is_chosen_stays_and_the_arrows_go_on_from_there() {
    for on in [true, false] {
        let mut stage = styled((900.0, 560.0), &["a.txt", "b.txt", "c.txt", "d.txt"]);
        turn(&mut stage, !on);
        stage.select(&["b.txt"]);
        turn(&mut stage, on);
        assert_eq!(stage.chosen(), ["b.txt"]);
        stage.press("shift down");
        assert_eq!(stage.chosen(), ["b.txt", "c.txt"]);
    }
}

#[test]
fn what_is_carried_still_lands_in_the_folder_under_the_pointer() {
    // Without a turn on the way it is carried too, or this would say nothing.
    for (from_mac, to_mac) in [(true, true), (false, false), (false, true), (true, false)] {
        let mut stage = styled((900.0, 560.0), &["a.txt", "b.txt", "zoo/kept.txt"]);
        turn(&mut stage, from_mac);
        stage.rest();
        // A file is taken by its name: an empty part of its row begins a frame around rows, and a
        // box may lie over its picture.
        let item = stage.item("a.txt");
        let elements = stage.window.elements();
        let mut words = elements.iter().filter(|el| el.path.contains(&item));
        let name = words.find(|el| el.text.as_deref() == Some("a.txt"));
        let [x, y, wide, high] = name.expect("its name is written").rect;
        let (x, y) = (x + wide / 2.0, y + high / 2.0);
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.frame(FRAME);
        for step in 1..=4_u8 {
            stage.window.pointer_move(x, y + 4.0 * f32::from(step));
            stage.window.frame(FRAME);
        }
        turn(&mut stage, to_mac);
        let to = stage.at(&stage.item("zoo"));
        for _ in 0..3 {
            stage.window.pointer_move(to.0, to.1);
            stage.window.frame(FRAME);
        }
        stage.window.pointer_up(to.0, to.1);
        stage.comes_to("the file in the folder", |stage| stage.is("zoo/a.txt"));
        assert!(!stage.is("a.txt") && stage.is("b.txt"));
    }
}
