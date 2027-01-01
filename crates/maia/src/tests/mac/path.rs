//! The path at the foot of a panel in the style of macOS.

use maia_config::Command;

use super::{Stage, styled};

/// The names of the steps of the path, from the left.
fn steps(stage: &mut Stage) -> Vec<String> {
    stage.rest();
    let id = stage.app().panels.active();
    let within = format!("crumbs%2F{id}/");
    let elements = stage.window.elements();
    let words = elements.iter().filter(|el| el.path.contains(&within));
    words.filter_map(|el| el.text.clone()).collect()
}

#[test]
fn the_one_thing_that_is_chosen_is_the_last_step_of_the_path() {
    let mut stage = styled((900.0, 560.0), &["in/a.txt", "one.txt", "two.txt"]);
    let bare = steps(&mut stage);
    for name in ["one.txt", "in"] {
        stage.select(&[name]);
        let mut with = bare.clone();
        with.push(name.to_owned());
        assert_eq!(steps(&mut stage), with);
    }
    stage.select(&["one.txt", "two.txt"]);
    assert_eq!(steps(&mut stage), bare, "several are none of them");
    stage.run(Command::SelectNone);
    assert_eq!(steps(&mut stage), bare);
}

#[test]
fn a_panel_with_no_room_for_it_keeps_the_folder_whole() {
    let long = "A name that is much too long for what is left beside the folder it is in.txt";
    let mut stage = styled((560.0, 420.0), &[long]);
    let bare = steps(&mut stage);
    stage.select(&[long]);
    let with = steps(&mut stage);
    assert!(!bare.is_empty() && with[..bare.len()] == bare, "{with:?}");
    for el in stage.window.elements() {
        let [x, _, wide, _] = el.rect;
        let is_step = el.path.contains("crumb-chosen%2F");
        assert!(
            !is_step || x + wide <= 560.5,
            "it leaves the window: {:?}",
            el.rect
        );
    }
}
