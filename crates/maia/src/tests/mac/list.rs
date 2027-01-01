//! The list of the style of macOS: a tree as in Finder, stripes, and the headings of groups.

use maia_config::Command;

use super::{Stage, styled};
use crate::list::Mode;
use crate::tab::{Reach, Step};

const FILES: [&str; 7] = [
    "a/x/deep.txt",
    "a/y.txt",
    "b/z.txt",
    "c.txt",
    "d.txt",
    "e.md",
    "f.png",
];

fn mode(stage: &mut Stage) -> Mode {
    stage.app().tab().mode()
}

#[test]
fn the_button_and_the_keys_lead_to_the_same_list() {
    let mut stage = styled((900.0, 560.0), &FILES);
    let button = |stage: &mut Stage| {
        let id = stage.app().panels.active();
        ["view_tree", "view_details"]
            .map(|name| format!("{id}/{name}"))
            .into_iter()
            .find(|key| stage.finds(key).is_some())
            .expect("the button for a list")
    };
    stage.run(Command::ViewMedium);
    let list = button(&mut stage);
    stage.click(&list);
    assert_eq!(mode(&mut stage), Mode::Tree);
    stage.run(Command::ViewMedium);
    stage.run(Command::ViewTree);
    assert_eq!(mode(&mut stage), Mode::Tree);
    // With groups there is nothing to unfold, as in Finder, and without them there is again.
    stage.run(Command::GroupType);
    assert_eq!(mode(&mut stage), Mode::Details);
    assert_eq!(
        stage.app().tab().view.groups.len(),
        4,
        "a folder and three kinds"
    );
    stage.run(Command::ViewMedium);
    let list = button(&mut stage);
    stage.click(&list);
    assert_eq!(mode(&mut stage), Mode::Details);
    stage.run(Command::GroupNone);
    assert_eq!(mode(&mut stage), Mode::Tree);
    // Whoever asks for a list without arrows gets it, and keeps it.
    stage.run(Command::ViewDetails);
    stage.run(Command::GroupNone);
    assert_eq!(mode(&mut stage), Mode::Details);
}

#[test]
fn option_opens_all_that_is_below_a_folder() {
    let mut stage = styled((900.0, 560.0), &FILES);
    stage.run(Command::ViewTree);
    let few = stage.names();
    let a = stage.item("a");
    stage.click(&a);
    stage.press("alt right");
    assert!(stage.names().contains(&"deep.txt".to_owned()));
    stage.press("alt left");
    assert_eq!(stage.names(), few);
    let (x, y) = stage.at(&format!("{a}/arrow"));
    stage.hold("alt");
    stage.window.pointer_move(x, y);
    stage.window.pointer_down(x, y);
    stage.window.pointer_up(x, y);
    stage.hold("");
    stage.rest();
    assert!(stage.names().contains(&"deep.txt".to_owned()));
}

#[test]
fn stripes_go_on_to_the_end_of_the_list_and_are_in_nobodys_way() {
    let mut stage = styled((900.0, 560.0), &FILES);
    stage.run(Command::ViewTree);
    let list = stage.rect(&crate::list::key(stage.window.state.tab()));
    let [x, top, _, high] = stage.rect("empty");
    let [_, last, _, row] = stage.rect(&stage.item("f.png"));
    assert!(
        (top - (last + row)).abs() < 0.6,
        "they begin below the last row"
    );
    assert!((top + high - (list[1] + list[3])).abs() < 0.6);
    // Nothing is there to scroll to.
    stage.wheel((x + 300.0, top + 40.0), -6.0, "");
    assert_eq!(stage.app().tab().scroll, 0.0);
    // A press there lets go of what is chosen, and a band can begin there.
    stage.click(&stage.item("c.txt"));
    stage.carry((x + 300.0, top + 50.0), (x + 302.0, last + 5.0));
    assert_eq!(stage.chosen(), ["f.png"]);
    stage.carry((x + 300.0, top + 50.0), (x + 301.0, top + 50.0));
    assert_eq!(stage.chosen(), [""; 0]);
}

#[test]
fn rows_below_high_headings_are_where_the_keyboard_and_the_hand_look_for_them() {
    let mut stage = styled((900.0, 420.0), &FILES);
    stage.run(Command::ViewTree);
    stage.run(Command::GroupType);
    let [_, top, _, high] = stage.rect(&crate::list::key(stage.window.state.tab()));
    let names = stage.names();
    stage.click(&stage.item(&names[0]));
    for name in &names {
        assert_eq!(stage.chosen(), std::slice::from_ref(name));
        let [x, y, w, h] = stage.rect(&stage.item(name));
        assert!(
            y >= top - 0.5 && y + h <= top + high + 0.5,
            "{name} is seen"
        );
        // A band over its lower half takes it alone.
        stage.carry((x + w * 0.6, y + h - 2.0), (x + w * 0.6 + 8.0, y + h / 2.0));
        assert_eq!(stage.chosen(), std::slice::from_ref(name));
        stage.press("down");
    }
}

#[test]
fn where_the_keyboard_is_can_always_be_seen() {
    let mut stage = styled((900.0, 560.0), &FILES);
    for view in [
        Command::ViewTree,
        Command::ViewDetails,
        Command::ViewList,
        Command::ViewMedium,
        Command::ViewColumns,
    ] {
        stage.run(view);
        for reach in [Reach::One, Reach::Run, Reach::Keep] {
            // Over the folder twice: on to what is not chosen, and back to what is.
            for step in [1, 1, 1, -1, -1, -1].map(Step::By) {
                stage.app().tab_mut().step(step, reach);
                stage.app().input.by_keys = true;
                stage.rest();
                let app = stage.app();
                let tab = app.tab();
                let at = tab.choice.cursor.unwrap();
                let says = tab.choice.marks.len() == 1 && tab.choice.marks.has(at);
                let is_marked = app.marks_cursor(tab, at);
                let marked = tab.view.items.iter();
                let marked = marked.filter(|id| app.marks_cursor(tab, **id)).count();
                assert_eq!(marked, usize::from(is_marked), "nothing else is");
                match reach {
                    // What is chosen says it, and Finder shows nothing more.
                    Reach::One => assert!(says && !is_marked, "{view:?}"),
                    Reach::Run => assert!(tab.choice.marks.has(at) && !is_marked, "{view:?}"),
                    Reach::Keep => assert!(says || is_marked, "{view:?} {step:?}"),
                }
            }
        }
    }
    // Nothing chosen: the next key is for the item that was let go.
    stage.run(Command::ViewTree);
    let c = stage.item("c.txt");
    stage.click(&c);
    stage.hold("ctrl");
    stage.click(&c);
    stage.hold("");
    assert_eq!(stage.chosen(), [""; 0]);
    let app = stage.app();
    let at = app.tab().choice.cursor.unwrap();
    assert!(app.marks_cursor(app.tab(), at));
}
