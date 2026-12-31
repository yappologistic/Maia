//! Questions before something is lost: what the keys do, and that it is plain to see.

use super::*;

/// Asks in this style whether `a.txt` is deleted for good, after it was chosen with the pointer.
fn asked(is_windows: bool) -> Stage {
    let (size, files) = ((1000.0, 700.0), ["a.txt"]);
    let mut stage = if is_windows {
        styled(size, &files)
    } else {
        Stage::sized(size, &files)
    };
    let item = stage.item("a.txt");
    stage.click(&item);
    stage.press("shift delete");
    stage.sees("Delete “a.txt” for good?");
    stage
}

#[test]
fn return_leaves_the_file_and_cancel_is_seen_to_have_the_keyboard() {
    for is_windows in [false, true] {
        let mut stage = asked(is_windows);
        assert!(
            stage.is_ringed("ask/no"),
            "in the style of Windows: {is_windows}"
        );
        assert!(!stage.is_ringed("ask/0"));
        stage.press("enter");
        assert!(!stage.shows("for good?") && stage.is("a.txt"));
    }
}

/// Windows has the button that deletes before the one that does nothing.
#[test]
fn the_keys_beside_the_question_lead_to_the_button_that_deletes() {
    for (is_windows, keys) in [(false, "tab"), (true, "shift tab")] {
        let mut stage = asked(is_windows);
        stage.press(keys);
        assert!(stage.is_ringed("ask/0") && !stage.is_ringed("ask/no"));
        assert!(stage.is("a.txt"));
        stage.press("enter");
        stage.comes_to("it is gone", |stage| !stage.is("a.txt"));

        let stage = asked(is_windows);
        for (said, is_said) in [("Tab", true), ("then", true), ("Shift", is_windows)] {
            let is_said = is_said && can::TAB_TO_BUTTONS;
            assert_eq!(stage.shows(said), is_said, "{said}, Windows: {is_windows}");
        }
    }
}

#[test]
fn a_question_about_another_thing_is_as_it_was() {
    let mut stage = Stage::new(&["a.txt"]);
    let ask = crate::ask::Ask::new(&maia_ui::icons::WRENCH, "Go on?", "It harms nobody.");
    stage.app().show(ask.answer("Go On", |_, _| {}));
    stage.rest();
    assert!(!stage.is_ringed("ask/no") && !stage.is_ringed("ask/0"));
    assert!(!stage.shows("then"));
    stage.press("tab");
    stage.press("shift tab");
    assert!(stage.is_ringed("ask/0"), "once the keyboard is used");
}

/// Who changes their mind with the button of the mouse down has the keyboard at that button.
#[test]
fn a_button_that_was_nearly_pressed_is_seen_to_have_the_keyboard() {
    let mut stage = asked(false);
    let (at, away) = (stage.at("ask/0"), (500.0, 600.0));
    stage.carry(at, away);
    assert!(stage.is("a.txt") && stage.shows("for good?"));
    assert!(stage.is_ringed("ask/0") && !stage.is_ringed("ask/no"));
}
