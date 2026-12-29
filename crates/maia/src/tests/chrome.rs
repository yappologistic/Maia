//! What is around the lists in the manner of Windows: each part starts the command it stands for,
//! for its own panel, and the parts are in one line. Maia's own look has none of it.

use super::Stage;
use super::command_bar::{WIDE, styled};

/// The keys of the elements on screen that have `part` in them.
fn keys(stage: &Stage, part: &str) -> Vec<String> {
    let elements = stage.window.elements();
    let keys = elements.iter().filter(|el| !el.exiting);
    let keys = keys.filter_map(|el| el.key.clone());
    keys.filter(|key| key.contains(part)).collect()
}

#[test]
fn maias_own_look_has_none_of_the_parts_of_the_style() {
    let own = Stage::sized(WIDE, &["a.txt"]);
    let windows = styled(WIDE, &["a.txt"]);
    let part = "side-options";
    assert!(keys(&own, part).is_empty(), "{part}");
    assert_eq!(keys(&windows, part).len(), 1, "{part}");
}

#[test]
fn options_are_at_the_foot_of_the_sidebar_apart_from_what_scrolls() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let [_, top, _, high] = stage.rect("side-list");
    let [_, row, _, _] = stage.rect("side-options");
    assert!(top + high <= row, "{top} {high} {row}");
    stage.click("side-options");
    assert!(stage.app().over.dialog.is_some());
    assert!(stage.shows("Options"));
}
