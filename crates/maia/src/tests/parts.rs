//! What the style of Windows changes inside the window: the lists, the cards of the options, menus
//! and what stands in them. Maia's own style has none of it.

use maia_config::Command;

use super::Stage;
use super::command_bar::{WIDE, styled};

const FILES: [&str; 3] = ["one.txt", "three.txt", "two.txt"];

/// The place of the element `end` in the line of the item called `name`.
fn part(stage: &Stage, name: &str, end: &str) -> Option<[f32; 4]> {
    let line = stage.item(name);
    let elements = stage.window.elements();
    let mut in_line = elements
        .iter()
        .filter(|el| !el.exiting && el.path.contains(&line));
    in_line
        .find(|el| el.key.as_deref() == Some(end) && el.opacity > 0.0)
        .map(|el| el.rect)
}

/// Whether the item that the keyboard is at is marked.
fn is_marked(stage: &mut Stage) -> bool {
    let app = stage.app();
    let tab = app.tab();
    let at = tab.choice.cursor;
    at.is_some_and(|id| app.marks_cursor(tab, id))
}

#[test]
fn where_the_keyboard_is_shows_in_the_manner_of_windows_once_it_is_used() {
    let mut stage = styled(WIDE, &FILES);
    stage.select(&["one.txt", "three.txt"]);
    assert!(!is_marked(&mut stage));
    // Copying is done beside the pointer too and moves nothing.
    stage.press("ctrl c");
    assert!(!is_marked(&mut stage));
    stage.press("ctrl down");
    assert!(is_marked(&mut stage));
    stage.click(&stage.item("one.txt"));
    stage.select(&["one.txt", "three.txt"]);
    assert!(!is_marked(&mut stage));

    let mut own = Stage::sized(WIDE, &FILES);
    own.select(&["one.txt", "three.txt"]);
    assert!(is_marked(&mut own));
}

#[test]
fn a_box_stands_before_the_sign_and_nothing_moves_when_it_comes() {
    let mut stage = styled(WIDE, &FILES);
    stage.app().settings.selection_boxes = true;
    stage.select(&["one.txt"]);
    stage.rest();
    let before = part(&stage, "one.txt", "name").unwrap();
    assert_eq!(part(&stage, "one.txt", "box"), None);
    stage.select(&["one.txt", "two.txt"]);
    stage.rest();
    let after = part(&stage, "one.txt", "name").unwrap();
    assert_eq!(before, after);
    // The sign is as wide as a line of the list is given for it, right before the name.
    let mark = part(&stage, "one.txt", "box").unwrap();
    let middle = mark[0] + mark[2] / 2.0;
    let sign = after[0] - crate::inspect::ROW;
    assert!(middle + 7.5 < sign, "{mark:?} {after:?}");
    // Without boxes there is no room for them.
    stage.app().settings.selection_boxes = false;
    stage.rest();
    let without = part(&stage, "one.txt", "name").unwrap();
    assert!(without[0] < after[0], "{without:?} {after:?}");
}

#[test]
fn a_menu_beside_a_menu_lies_over_its_edge_in_the_manner_of_windows() {
    let aside = |mut stage: Stage| {
        stage.select(&["one.txt"]);
        stage.run(Command::ContextMenu);
        stage.click(&stage.called("menuitem", "Copy As"));
        let menus: Vec<[f32; 4]> = {
            let elements = stage.window.elements();
            let menus = elements
                .iter()
                .filter(|el| !el.exiting && el.role == "menu");
            menus.map(|el| el.rect).collect()
        };
        assert_eq!(menus.len(), 2, "{menus:?}");
        menus[1][0] - menus[0][0] - menus[0][2]
    };
    // It hides the edge, and not the ends of the lines beyond that.
    let over = -aside(styled(WIDE, &FILES));
    assert!((3.0..8.0).contains(&over), "{over}");
    assert!(aside(Stage::sized(WIDE, &FILES)) >= 0.0);
}

#[test]
fn the_buttons_below_a_text_do_not_touch_the_edges_of_their_line() {
    let mut stage = styled(WIDE, &FILES);
    stage.choose("one.txt");
    stage.press("shift f4");
    let save = stage.rect("save");
    let least = 24.0 - 0.1;
    assert!(
        save[3] >= least && save[3] <= maia_ui::style::FOOT - 4.0,
        "{save:?}"
    );
}
