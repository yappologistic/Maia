//! The bars of the window: the path, the ways, the tabs.

use maia_config::Command;

use super::Stage;

/// What is said once the pointer rests on what is called `label`.
fn help(stage: &Stage, label: &str) -> String {
    let elements = stage.window.elements();
    let is = |el: &&rune::ElementInfo| el.role == "button" && el.label.as_deref() == Some(label);
    elements.iter().find(is).unwrap().help.clone().unwrap()
}

#[test]
fn the_ways_say_where_they_lead() {
    let mut stage = Stage::new(&["Work/Plans/a.txt"]);
    stage.go("Work/Plans");
    stage.go("Work");
    assert!(help(&stage, "Back").starts_with("Back to Plans"));
    assert!(help(&stage, "Up").starts_with("Up to Home"));
    let id = stage.app().panels.active();
    assert_eq!(stage.app().leads(id, Command::Forward), None);
    stage.run(Command::Back);
    assert!(help(&stage, "Forward").starts_with("Forward to Work"));
    // The list of everything below is left for the folder itself.
    stage.run(Command::ToggleFlatten);
    assert!(help(&stage, "Back").starts_with("Back to Plans"));
    assert!(help(&stage, "Up").starts_with("Up to Plans"));
}

#[test]
fn a_ribbon_after_the_path_keeps_the_folder_among_the_bookmarks() {
    let mut stage = Stage::new(&["Work/a.txt"]);
    // The home folder has its place in the sidebar and needs none.
    assert!(!stage.labels("button").contains(&"Add Bookmark".into()));
    stage.go("Work");
    let ribbon = stage.called("button", "Add Bookmark");
    stage.click(&ribbon);
    let work = stage.path("Work");
    assert_eq!(stage.app().saved.bookmarks, [work]);
    let ribbon = stage.called("button", "Remove Bookmark");
    stage.click(&ribbon);
    assert_eq!(stage.window.state.saved.bookmarks.len(), 0);
}

#[test]
fn a_view_that_is_kept_for_a_folder_has_a_sign() {
    let mut stage = Stage::new(&["Work/a.txt"]);
    stage.go("Work");
    assert_eq!(help(&stage, "View"), "View");
    let view = maia_config::saved::SavedView {
        scope: maia_fs::look::SaveScope::ThisFolder,
        view: stage.app().tab().settings.clone(),
    };
    let work = stage.path("Work");
    stage.app().saved.views.insert(work, view);
    stage.go("");
    stage.go("Work");
    assert_eq!(help(&stage, "View"), "View, saved for this folder");
}

#[test]
fn the_filter_tells_how_much_it_found() {
    let mut stage = Stage::new(&["birch.txt", "bird.txt", "cedar.txt"]);
    stage.write("bir");
    assert!(
        stage.labels("text").contains(&"2 items fit".into()),
        "{:?}",
        stage.labels("text")
    );
    stage.write("d");
    assert!(stage.labels("text").contains(&"1 item fits".into()));
}

#[test]
fn a_path_can_be_typed_in_a_narrow_window_that_is_filtered() {
    let mut stage = Stage::sized((420.0, 500.0), &["birch.txt", "Work/"]);
    stage.write("bir");
    stage.run(Command::AddressBar);
    assert!(stage.labels("textbox").contains(&"Path".into()));
}
