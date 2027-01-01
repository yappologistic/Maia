//! The bars of the window: the path, the ways, the tabs.

use std::time::{Duration, Instant};

use maia_config::Command;

use super::Stage;
use super::command_bar::styled;
use crate::panels::Id;
use crate::tab::Moment;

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

/// The button for a folder in the panel `id`: whether it can be pressed. `None` where there is none.
fn makes(stage: &Stage, id: Id) -> Option<bool> {
    let key = format!("{id}/new_folder");
    let elements = stage.window.elements();
    let mut shown = elements.iter().filter(|el| !el.exiting);
    let button = shown.find(|el| el.key.as_ref() == Some(&key))?;
    assert_eq!(
        (button.role, button.label.as_deref()),
        ("button", Some("New Folder"))
    );
    Some(!button.disabled)
}

fn shows_in(stage: &mut Stage, id: Id, path: std::path::PathBuf) {
    stage.app().go(id, Moment::new(path));
    stage.rest();
}

#[test]
fn a_button_makes_a_folder_in_its_own_panel_and_asks_for_the_name() {
    let mut stage = Stage::sized((1400.0, 700.0), &["l/a.txt", "r/b.txt"]);
    let left = stage.app().panels.active();
    stage.run(Command::SplitRight);
    let right = stage.app().panels.active();
    for (id, name) in [(left, "l"), (right, "r")] {
        let folder = stage.path(name);
        shows_in(&mut stage, id, folder);
    }
    assert_eq!(stage.app().panels.active(), right);
    // It tells its key like the others.
    let keys = crate::keys::caps(&stage.app().keymap, Command::NewFolder);
    assert!(help(&stage, "New Folder").contains(keys.last().unwrap()));

    // Whoever presses twice wants one folder.
    let at = stage.at(&format!("{left}/new_folder"));
    stage.double_click(at);
    stage.comes_to("its name is asked for", |stage| {
        let rename = stage.app().underway.rename.as_ref();
        rename.is_some_and(|it| it.path.ends_with("l/New folder"))
    });
    assert_eq!(stage.app().panels.active(), left);
    stage.write("Lamps");
    stage.press("enter");
    stage.comes_to("it has its name", |stage| stage.is("l/Lamps"));
    let made = |name: &str| std::fs::read_dir(stage.path(name)).unwrap().count();
    assert_eq!((made("l"), made("r")), (2, 1));
}

/// The folder is often there between the two presses of a double click. The second one takes the
/// keyboard to the button, which is no reason to keep the name that nobody typed.
#[test]
fn a_slow_double_click_still_asks_for_the_name_of_the_folder() {
    let mut stage = Stage::new(&["a.txt"]);
    let id = stage.app().panels.active();
    let (x, y) = stage.at(&format!("{id}/new_folder"));
    stage.window.pointer_move(x, y);
    let asks = |stage: &mut Stage| {
        let rename = stage.app().underway.rename.as_ref();
        rename.is_some_and(|it| it.path.ends_with("New folder"))
    };
    stage.window.pointer_down(x, y);
    stage.window.pointer_up(x, y);
    let begun = Instant::now();
    while !asks(&mut stage) {
        assert!(begun.elapsed() < Duration::from_secs(20), "no name");
        // The clock of the window hardly goes on, so that the next press belongs to this one.
        stage.window.frame(0.0001);
        std::thread::sleep(Duration::from_millis(1));
    }
    // The field is drawn and has the keyboard.
    for _ in 0..3 {
        stage.window.frame(0.0001);
    }
    for _ in 0..2 {
        stage.window.pointer_down(x, y);
        stage.window.pointer_up(x, y);
        stage.rest();
        assert!(asks(&mut stage), "the next press ended it");
    }
    stage.write("Lamps");
    stage.press("enter");
    stage.comes_to("it has its name", |stage| stage.is("Lamps"));
    // A moment later the same presses make the next folder and leave this one alone.
    stage.window.frame(1.0);
    stage.double_click((x, y));
    stage.comes_to("the next one is made", |stage| stage.is("New folder"));
    assert!(stage.is("Lamps"));
}

#[test]
fn the_button_for_a_folder_is_off_where_none_can_be_made() {
    let mut stage = Stage::new(&["in/one.txt", "a.txt"]);
    let id = stage.app().panels.active();
    assert_eq!(makes(&stage, id), Some(true));
    shows_in(&mut stage, id, crate::place::COMPUTER.into());
    assert_eq!(makes(&stage, id), Some(false), "the computer");
    stage.click(&format!("{id}/new_folder"));
    assert!(stage.app().underway.rename.is_none());

    if maia_base::can::TRASH {
        let bin = stage.app().engines.around.bin.front();
        shows_in(&mut stage, id, bin);
        assert_eq!(makes(&stage, id), Some(false), "the trash");
    }
    let smart = maia_fs::smart::SmartFolder {
        name: "Texts".into(),
        root: stage.path("in"),
        query: "one".into(),
        ..Default::default()
    };
    stage.app().keep_smart(smart);
    stage.sees("one.txt");
    assert_eq!(makes(&stage, id), Some(false), "what was looked for");
    stage.run(Command::Home);
    assert_eq!(makes(&stage, id), Some(true));
    // A page in place of the list has no buttons for a list.
    stage.run(Command::SpaceUsed);
    assert_eq!(makes(&stage, id), None);
}

#[test]
fn there_is_one_button_for_what_is_new() {
    let mut stage = styled((1000.0, 700.0), &["a.txt"]);
    let id = stage.app().panels.active();
    assert!(stage.shows("New"), "the command bar has it");
    assert_eq!(makes(&stage, id), None);
    stage.app().settings.command_bar = false;
    stage.app().settings_changed();
    stage.rest();
    assert!(!stage.shows("New"));
    assert_eq!(makes(&stage, id), Some(true));
}

/// What of the bar of the panel `id` can be pressed: its key, and where it is from left to right.
fn on_bar(stage: &Stage, id: Id) -> Vec<(String, [f32; 4], [f32; 4])> {
    let elements = stage.window.elements();
    let bar = format!("tools/{id}");
    let is_in = |el: &rune::ElementInfo| {
        let mut up = el.parent;
        while let Some(at) = up {
            if elements[at].key.as_ref() == Some(&bar) {
                return true;
            }
            up = elements[at].parent;
        }
        false
    };
    let pressed = elements
        .iter()
        .filter(|el| !el.exiting && el.role == "button" && is_in(el));
    let told = pressed.map(|el| (el.key.clone().unwrap_or_default(), el.rect, el.visible));
    let mut told: Vec<_> = told.collect();
    told.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
    told
}

#[test]
fn all_on_the_bar_has_its_room_with_the_button_for_a_folder() {
    let long = "The plans for the garden behind the house";
    let file = format!("{long}/a.txt");
    let mut seen = [0, 0];
    for (is_styled, side, splits, wide) in [false, true]
        .into_iter()
        .flat_map(|style| [true, false].map(|side| (style, side)))
        .flat_map(|(style, side)| [0, 1, 2].map(|splits| (style, side, splits)))
        .flat_map(|(style, side, splits)| {
            let sizes = [420.0, 640.0, 700.0, 860.0, 1000.0, 1180.0, 1600.0];
            sizes.map(|wide| (style, side, splits, wide))
        })
    {
        let size = (wide, 320.0);
        let mut stage = if is_styled {
            styled(size, &[&file])
        } else {
            Stage::sized(size, &[&file])
        };
        stage.app().settings.split_button = splits == 1;
        if !side {
            stage.run(Command::ToggleSidebar);
        }
        stage.go(long);
        for _ in 0..splits {
            stage.run(Command::SplitRight);
        }
        for id in stage.app().panels.tree.leaves() {
            let what = format!("styled {is_styled}, side {side}, {splits} splits, {wide}");
            let all = on_bar(&stage, id);
            let has = |command: &str| {
                all.iter()
                    .any(|(key, ..)| key == &format!("{id}/{command}"))
            };
            let [_, _, room, _] = stage.rect(&format!("panel/{id}"));
            if room < 180.0 {
                // Not even the way back, the filter and the menu have room there.
                assert!(!has("new_folder"), "{what}");
                continue;
            }
            assert!(has("more"), "{what}");
            for (key, rect, visible) in &all {
                let is_whole = (0..4).all(|at| (rect[at] - visible[at]).abs() <= 1.0);
                assert!(is_whole, "{what}: {key} at {rect:?} is seen at {visible:?}");
            }
            for pair in all.windows(2) {
                let [(left, a, _), (right, b, _)] = pair else {
                    continue;
                };
                assert!(a[0] + a[2] <= b[0] + 0.5, "{what}: {left} is over {right}");
            }
            // It goes before the others do, which were there first.
            let makes = has("new_folder");
            assert!(!makes || has("view") && has("toggle_inspector"), "{what}");
            seen[usize::from(makes)] += 1;
        }
    }
    assert!(
        seen.iter().all(|times| *times > 5),
        "with and without: {seen:?}"
    );
}
