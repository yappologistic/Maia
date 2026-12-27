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
fn a_bookmark_is_seen_wherever_it_was_set() {
    let mut stage = Stage::new(&["Work/a.txt"]);
    // The home folder is in the sidebar already. Its ribbon comes with the bookmark.
    stage.run(Command::ToggleBookmark);
    stage.called("button", "Remove Bookmark");
    stage.run(Command::ToggleSidebar);
    stage.select(&["Work"]);
    stage.run(Command::ToggleBookmark);
    assert!(stage.shows("Bookmarked Work"));
    stage.run(Command::ToggleBookmark);
    assert!(stage.shows("Removed the bookmark of Work"));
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

/// A window with a tab for each of `names`, the last in front.
fn with_tabs(size: (f32, f32), names: &[&str]) -> Stage {
    let files: Vec<String> = names.iter().map(|name| format!("{name}/a.txt")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let mut stage = Stage::sized(size, &files);
    for (at, name) in names.iter().enumerate() {
        if at > 0 {
            stage.run(Command::NewTab);
        }
        stage.go(name);
    }
    stage
}

fn titles(stage: &Stage) -> Vec<String> {
    let tabs = stage.window.state.panels.now().tabs();
    tabs.iter().map(crate::tab::Tab::title).collect()
}

/// The middle of the cross of the tab at `at`.
fn cross(stage: &Stage, at: usize) -> (f32, f32) {
    let id = stage.window.state.panels.now().tabs()[at].id;
    stage.at(&format!("close-tab/{id}"))
}

#[test]
fn tabs_are_closed_one_after_the_other_under_a_still_pointer() {
    let mut stage = with_tabs((900.0, 500.0), &["one", "two", "three", "four", "five"]);
    let id = stage.app().panels.now().tabs()[1].id;
    stage.click(&format!("tab/{id}"));
    let (x, y) = cross(&stage, 1);
    for left in [4, 3, 2] {
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.pointer_up(x, y);
        stage.rest();
        assert_eq!(titles(&stage).len(), left);
        let front = stage.app().panels.now().front();
        if front == 1 {
            let (now, _) = cross(&stage, 1);
            assert!((now - x).abs() < 1.0, "{now} for {x}");
        }
    }
    // Once the pointer has gone they take the room there is.
    let wide = |stage: &Stage| {
        let id = stage.window.state.panels.now().tabs()[0].id;
        stage.rect(&format!("tab/{id}"))[2]
    };
    let before = wide(&stage);
    stage.window.pointer_move(400.0, 400.0);
    stage.rest();
    assert!(wide(&stage) > before);
}

#[test]
fn narrow_tabs_change_places_once_the_pointer_is_halfway_into_the_next() {
    let names = ["one", "two", "three", "four", "five", "six", "seven"];
    let mut stage = with_tabs((1000.0, 500.0), &names);
    let id = stage.app().panels.now().tabs()[1].id;
    let key = format!("tab/{id}");
    assert!(stage.rect(&key)[2] < 120.0);
    // The one in front has more room than the next.
    stage.click(&key);
    let [x, y, wide, high] = stage.rect(&key);
    let id = stage.app().panels.now().tabs()[2].id;
    let next = stage.rect(&format!("tab/{id}"))[2];
    assert!(next < wide);
    let from = (x + 10.0, y + high * 0.5);
    let to = |part: f32| (x + wide + next * part, y + high * 0.5);
    stage.carry(from, to(0.4));
    assert_eq!(titles(&stage)[..3], ["one", "two", "three"]);
    stage.carry(from, to(0.6));
    assert_eq!(titles(&stage)[..4], ["one", "three", "two", "four"]);
}

#[test]
fn all_tabs_are_a_press_away_where_not_all_are_seen() {
    let names = [
        "one", "two", "three", "four", "five", "six", "seven", "eight",
    ];
    let mut stage = with_tabs((640.0, 480.0), &names);
    let in_sight = |stage: &Stage| {
        let panel = stage.window.state.panels.now();
        let [x, _, wide, _] = stage.rect(&format!("tab/{}", panel.tab().id));
        let [left, _, room, _] = stage.rect(&format!("tabs/{}", panel.id));
        x >= left - 0.5 && x + wide <= left + room + 0.5
    };
    assert!(in_sight(&stage), "the last one was opened last");
    stage.run(Command::Tab1);
    assert!(in_sight(&stage));
    let all = stage.called("button", "All tabs");
    stage.click(&all);
    stage.write("fiv");
    stage.press("enter");
    assert_eq!(stage.app().tab().title(), "five");
    assert!(in_sight(&stage));
    stage.run(Command::CloseOtherTabs);
    assert!(!stage.labels("button").contains(&"All tabs".into()));
}

#[test]
fn tabs_with_one_name_say_where_they_are() {
    let mut stage = with_tabs((1180.0, 760.0), &["lamp/src", "boat/src"]);
    assert!(stage.shows("lamp") && stage.shows("boat"));
    stage.run(Command::CloseOtherTabs);
    assert!(!stage.shows("lamp"));
}
