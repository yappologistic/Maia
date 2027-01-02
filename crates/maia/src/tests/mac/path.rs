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

#[test]
fn the_path_goes_to_the_opened_folder_that_all_chosen_items_are_in() {
    let files = ["in/deep/a.txt", "in/b.txt", "in/c.txt", "one.txt"];
    let mut stage = styled((900.0, 560.0), &files);
    let bare = steps(&mut stage);
    stage.run(Command::ViewTree);
    let folder = stage.item("in");
    stage.click(&folder);
    stage.press("alt right");
    let with = |more: &[&str]| {
        let more = more.iter().map(|name| (*name).to_owned());
        bare.iter().cloned().chain(more).collect::<Vec<_>>()
    };
    stage.select(&["b.txt", "c.txt"]);
    assert_eq!(steps(&mut stage), with(&["in"]));
    stage.select(&["a.txt"]);
    assert_eq!(steps(&mut stage), with(&["in", "deep", "a.txt"]));
    stage.select(&["a.txt", "b.txt"]);
    assert_eq!(steps(&mut stage), bare, "they are in two folders");
    stage.select(&["one.txt"]);
    assert_eq!(steps(&mut stage), with(&["one.txt"]));
}

#[test]
fn in_a_narrow_window_folders_on_the_way_are_their_signs_alone() {
    let folder = "a folder/another folder/and one more/the last one";
    let at = |size| {
        let mut stage = styled(size, &[&format!("{folder}/a.txt")]);
        stage.go(folder);
        let names = steps(&mut stage);
        let links = stage.labels("link");
        let count = links.iter().filter(|it| it.starts_with("Go to ")).count();
        (names, count)
    };
    let (all, whole) = at((1400.0, 560.0));
    assert!(all.ends_with(&["and one more".into(), "the last one".into()]));
    let (few, count) = at((560.0, 420.0));
    assert!(few.len() < all.len() && few.last() == all.last(), "{few:?}");
    assert!(!few.contains(&"…".to_owned()), "{few:?}");
    assert_eq!(count, whole, "each is there to be pressed");
}

#[test]
fn the_words_at_the_foot_count_everything_together_as_finder_does() {
    let mut stage = styled((900.0, 500.0), &["a.txt", "b.png", "c.mp3", ".hidden"]);
    std::fs::create_dir(stage.path("Work")).unwrap();
    for (folder, count) in [("Work", "0 items"), ("", "4 items")] {
        stage.go(folder);
        let key = format!("said/{}", stage.app().panels.active());
        let elements = stage.window.elements();
        let said = elements.iter().find(|el| el.key.as_ref() == Some(&key));
        let said = said.and_then(|el| el.text.clone()).unwrap_or_default();
        assert!(said.starts_with(count), "{said}");
        let more = [" in files", "hidden"].iter().any(|it| said.contains(it));
        assert!(!more, "{said}");
    }
}
