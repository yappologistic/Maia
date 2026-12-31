//! What the style of Windows changes inside the window: the lists, the cards of the options, menus
//! and what stands in them. Maia's own style has none of it.

use maia_config::settings::CustomAction;
use maia_config::{Command, Keymap};
use maia_desktop::appearance::Scheme;

use super::Stage;
use super::command_bar::{WIDE, styled};
use crate::options::Options;
use crate::scenes::manner::put_on;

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
    let at = tab.at();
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

/// How much is seen of the letters of the name of the item called `name`, in what they are too.
fn is_seen(stage: &Stage, name: &str) -> f32 {
    let line = stage.item(name);
    let elements = stage.window.elements();
    let mut of_it = elements.iter().filter(|el| el.path.contains(&line));
    // A name may be broken before its ending.
    let is_name = |text: &str| text.replace('\u{200b}', "") == name;
    let words = of_it.find(|el| el.text.as_deref().is_some_and(is_name));
    words.expect("it is drawn").opacity
}

#[test]
fn a_file_that_was_cut_can_be_read_and_is_chosen_in_the_manner_of_windows() {
    for list in [Command::ViewDetails, Command::ViewLarge] {
        let mut stage = styled(WIDE, &FILES);
        stage.run(list);
        stage.select(&["one.txt"]);
        stage.strike("ctrl x");
        stage.rest();
        assert!(is_seen(&stage, "one.txt") > 0.99, "{list:?}");
        let line = stage.item("one.txt");
        let elements = stage.window.elements();
        let mut of_it = elements.iter().filter(|el| el.path.contains(&line));
        assert!(
            of_it.any(|el| el.opacity > 0.0 && el.opacity < 0.6),
            "{list:?}: its sign is pale"
        );
    }

    let mut own = Stage::sized(WIDE, &FILES);
    own.select(&["one.txt"]);
    own.strike("ctrl x");
    own.rest();
    assert!(is_seen(&own, "one.txt") < 0.6);
}

/// The middle of the sign of the item called `name`, right before the name.
fn sign_of(stage: &Stage, name: &str) -> (f32, f32) {
    let line = stage.item(name);
    let elements = stage.window.elements();
    let mut words = elements.iter().filter(|el| !el.exiting);
    let words = words.find(|el| el.path.contains(&line) && el.text.as_deref() == Some(name));
    let [x, y, _, high] = words.unwrap().rect;
    (x - 8.0 - crate::inspect::ROW / 2.0, y + high / 2.0)
}

#[test]
fn a_file_is_carried_and_chosen_by_its_sign_beside_a_box() {
    for view in [Command::ViewDetails, Command::ViewTree, Command::ViewList] {
        let mut stage = styled(WIDE, &["into/", "one.txt", "three.txt", "two.txt"]);
        stage.app().settings.selection_boxes = true;
        stage.run(view);
        let (from, to) = (sign_of(&stage, "one.txt"), stage.at(&stage.item("into")));
        stage.carry(from, to);
        // Files that are let go wait for the next picture of the window.
        stage.pause();
        assert!(stage.is("into/one.txt"), "{view:?} {:?}", stage.chosen());
        // A press on it chooses that one alone, and one on the box ticks another.
        stage.select(&["into", "two.txt"]);
        stage.rest();
        let (x, y) = sign_of(&stage, "three.txt");
        stage.carry((x, y), (x, y));
        assert_eq!(stage.chosen(), ["three.txt"], "{view:?}");
        stage.click(&format!("{}/box", stage.item("two.txt")));
        assert_eq!(stage.chosen(), ["three.txt", "two.txt"], "{view:?}");
    }
}

#[test]
fn a_key_opens_nothing_that_is_not_shown_in_the_manner_of_windows() {
    let mut stage = styled(WIDE, &["in/a/x.txt", "in/b/"]);
    let inside = stage.path("in");
    let go = |stage: &mut Stage| {
        let id = stage.app().panels.active();
        stage.app().go(id, crate::tab::Moment::new(inside.clone()));
        stage.app().input.by_keys = false;
        stage.rest();
    };
    go(&mut stage);
    stage.press("enter");
    assert_eq!(stage.app().tab().path, inside);
    assert!(is_marked(&mut stage), "it is shown first");
    stage.press("enter");
    assert_eq!(stage.app().tab().path, inside.join("a"));
    // Nor does the one that goes into a folder.
    for (view, into) in [(Command::ViewColumns, "in/a"), (Command::ViewTree, "in")] {
        stage.run(view);
        go(&mut stage);
        stage.press("right");
        let tab = stage.app().tab();
        assert!(tab.path == inside && tab.open.is_empty(), "{view:?}");
        assert!(is_marked(&mut stage), "{view:?}");
        stage.press("right");
        let into = stage.path(into);
        let tab = stage.app().tab();
        assert_eq!(tab.path, into);
        assert_eq!(tab.open.contains(&inside.join("a")), into == inside);
    }
    stage.run(Command::ViewDetails);
    // A key that others may follow does so late, and shows it first as well.
    let own = [("activate", "Enter"), ("refresh", "Enter, H")];
    let own = own.map(|(command, keys)| (command.to_owned(), vec![keys.to_owned()]));
    let before = std::mem::replace(&mut stage.app().keymap, Keymap::new(&own.into()));
    go(&mut stage);
    for is_open in [false, true] {
        stage.press("enter");
        assert_ne!(stage.app().input.pressed.so_far(), []);
        for _ in 0..8 {
            stage.window.frame(0.1);
        }
        stage.rest();
        assert_eq!(stage.app().tab().path != inside, is_open);
    }
    stage.app().keymap = before;
    // A command that is chosen by its name opens it, with the pointer too.
    go(&mut stage);
    stage.run(Command::Palette);
    stage.write("open");
    let row = stage.called("option", "Open");
    stage.click(&row);
    assert_eq!(stage.app().tab().path, inside.join("a"));
    // What is typed in the filter says by itself that keys are used.
    go(&mut stage);
    stage.app().tab_mut().set_filter("b");
    stage.rest();
    assert!(is_marked(&mut stage));
    stage.press("enter");
    assert_eq!(stage.app().tab().path, inside.join("b"));
    // One that was let go with the pointer is still the one that keys and commands are for.
    go(&mut stage);
    stage.click(&stage.item("b"));
    stage.hold("ctrl");
    stage.click(&stage.item("b"));
    stage.hold("");
    assert_eq!(stage.chosen(), [] as [&str; 0]);
    assert!(is_marked(&mut stage));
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
    let mark = part(&stage, "one.txt", "box").unwrap();
    let middle = mark[0] + mark[2] / 2.0;
    let sign = sign_of(&stage, "one.txt").0 - crate::inspect::ROW / 2.0;
    assert!(middle + 7.5 < sign, "{mark:?} {after:?}");
    // Without boxes there is no room for them.
    stage.app().settings.selection_boxes = false;
    stage.rest();
    let without = part(&stage, "one.txt", "name").unwrap();
    assert!(without[0] < after[0], "{without:?} {after:?}");
}

/// The places of the options that are drawn, from the top, on the page of the files.
fn cards(stage: &mut Stage) -> Vec<[f32; 4]> {
    stage.window.update(|app, _| {
        let options = Options::finding(app, "folder");
        app.show(options);
    });
    stage.rest();
    let elements = stage.window.elements();
    let lines = elements.iter().filter(|el| {
        let key = el.key.as_deref().unwrap_or_default();
        !el.exiting && key.starts_with("options/one/")
    });
    let mut all: Vec<[f32; 4]> = lines.map(|el| el.rect).collect();
    all.sort_by(|a, b| a[1].total_cmp(&b[1]));
    all
}

/// The least that is between two of `cards`.
fn least_between(cards: &[[f32; 4]]) -> f32 {
    let pairs = cards.windows(2);
    pairs
        .map(|two| two[1][1] - two[0][1] - two[0][3])
        .fold(f32::INFINITY, f32::min)
}

#[test]
fn every_option_is_a_card_of_its_own_in_the_manner_of_windows() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let seen = stage.app().look.seen(68.0);
    let all = cards(&mut stage);
    assert!(all.len() > 2, "{all:?}");
    assert!(all.iter().all(|card| card[3] >= seen - 0.5), "{all:?}");
    assert!(least_between(&all) > 3.0, "{all:?}");
    let mut own = Stage::sized(WIDE, &["a.txt"]);
    let all = cards(&mut own);
    assert!(least_between(&all) < 0.5, "{all:?}");
}

#[test]
fn the_options_name_the_theme_that_is_seen() {
    for (scheme, name) in [
        (Scheme::Light, "Windows Light"),
        (Scheme::Dark, "Windows Dark"),
    ] {
        let mut stage = styled(WIDE, &["a.txt"]);
        // The half of the light is what was chosen, and the desktop is as it is.
        put_on(stage.app(), scheme, [0.0, 0.47, 0.83]);
        stage.app().settings.theme = maia_theme::OF_WINDOWS.0.into();
        stage.window.update(|app, _| {
            let options = Options::finding(app, "colour theme");
            app.show(options);
        });
        stage.rest();
        assert!(stage.shows(name), "{name}");
    }
}

#[test]
fn a_menu_beside_a_menu_lies_over_its_edge_in_the_manner_of_windows() {
    let aside = |mut stage: Stage| {
        stage.select(&["one.txt"]);
        stage.run(Command::ContextMenu);
        stage.click(&stage.called("menuitem", "Compress"));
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

#[test]
fn the_facts_of_a_file_are_a_part_with_a_heading_in_the_manner_of_windows() {
    let facts = |mut stage: Stage| {
        stage.choose("one.txt");
        stage.run(Command::ToggleInspector);
        stage.comes_to("the preview is there", |stage| stage.shows("Text"));
        stage.click(&stage.called("button", "Details"));
        let elements = stage.window.elements();
        let places = |end: &str| {
            let mut of = elements.iter().filter(|el| !el.exiting);
            let found = of.find(|el| el.key.as_ref().is_some_and(|key| key.ends_with(end)));
            found.map(|el| el.rect).unwrap()
        };
        let (size, changed) = (places("facts/Size"), places("facts/Modified"));
        // Both values begin at the same edge.
        assert!((size[0] - changed[0]).abs() < 0.1, "{size:?} {changed:?}");
        let mut headings = elements.iter().filter(|el| el.role == "heading");
        let is_named = headings.any(|el| !el.exiting && el.text.as_deref() == Some("Details"));
        (is_named, size[1] - places("/facts")[1])
    };
    let (windows, own) = (
        facts(styled(WIDE, &FILES)),
        facts(Stage::sized(WIDE, &FILES)),
    );
    assert_eq!((windows.0, own.0), (true, false));
    assert!(windows.1 > own.1 + 20.0, "{windows:?} {own:?}");
}

#[test]
fn the_menu_of_a_file_is_short_in_the_manner_of_windows() {
    let mut stage = styled(WIDE, &["a.txt", "b.txt"]);
    stage.right_click(&stage.item("a.txt"));
    let lines = stage.labels("menuitem");
    assert!(lines.len() <= 11, "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("More"));
    // What stands no longer in it is found as before.
    for (typed, line) in [
        ("copy to", "Copy To…"),
        ("delete perm", "Delete Permanently…"),
        ("shelf", "Add to Shelf"),
        ("relative", "Relative Path"),
        ("pin to", "Pin to Top"),
    ] {
        stage.write(typed);
        let found = stage.labels("menuitem");
        assert!(
            found.iter().any(|label| label.starts_with(line)),
            "{found:?}"
        );
        stage.press("escape");
    }
}

#[test]
fn counts_of_what_is_in_folders_have_no_columns_where_nobody_counts() {
    let mut stage = styled((1700.0, 900.0), &["in/a.txt"]);
    let counts = |stage: &mut Stage, on: bool| {
        stage.app().settings.folder_sizes = on;
        stage.app().keep_settings();
        stage.rest();
        stage.shows("Folders") && stage.shows("Files")
    };
    assert!(!counts(&mut stage, false));
    // Who orders the list by them wants to see them.
    stage
        .app()
        .tab_mut()
        .sort_by(maia_fs::look::SortKey::Files, None);
    assert!(counts(&mut stage, false));
}

#[test]
fn the_menu_of_a_folder_is_short_in_the_manner_of_windows() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.app().settings.custom_actions = vec![CustomAction {
        name: "Count Lines".into(),
        command: "true".into(),
        background: true,
        ..CustomAction::default()
    }];
    let menu = |stage: &mut Stage| {
        stage.window.update(|app, tx| app.menu_at(None, tx));
        stage.rest();
        stage.labels("menuitem")
    };
    let first = ["View", "Sort By", "Group By", "New", "Paste"];
    let last = ["Open Terminal Here", "Count Lines", "Properties", "More"];
    let lines = menu(&mut stage);
    assert_eq!(lines, [&first[..], &last].concat(), "nothing to undo");
    // What stands no longer in it is found as before.
    for (typed, line) in [
        ("new folder", "New Folder"),
        ("new file", "New File"),
        ("select all", "Select All"),
        ("date mod", "Date Modified"),
        ("refresh", "Refresh"),
        ("saved view", "Saved View Settings"),
        ("duplicates", "Find Duplicates…"),
        ("space", "Show Space Used"),
        ("tidy", "Tidy Folder…"),
        ("bookmark", "Add Bookmark"),
    ] {
        stage.write(typed);
        let found = [stage.labels("menuitem"), stage.labels("menuitemcheckbox")].concat();
        assert!(
            found.iter().any(|label| label.starts_with(line)),
            "{found:?}"
        );
        stage.press("escape");
    }
    stage.press("escape");
    // What a person put at the top stands there, and what can be taken back can be.
    stage.app().saved.pinned_ctx = vec!["refresh".into()];
    let file = stage.path("a.txt");
    stage.app().tab_mut().choose_path(&file);
    stage.rest();
    stage.run(Command::Duplicate);
    stage.comes_to("a copy is there", |stage| {
        stage.app().jobs.stack.next_undo().is_some()
    });
    let lines = menu(&mut stage);
    assert!(lines[0].starts_with("Refresh"), "{lines:?}");
    assert!(lines.contains(&"Undo".into()), "{lines:?}");
}

#[test]
fn actions_of_the_person_stay_in_the_short_menu_however_many_there_are() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let action = |name: &str| CustomAction {
        name: name.into(),
        command: "true".into(),
        background: true,
        ..CustomAction::default()
    };
    stage.app().settings.custom_actions = ["One", "Two"].map(action).into();
    stage.window.update(|app, tx| app.menu_at(None, tx));
    stage.rest();
    let lines = stage.labels("menuitem");
    assert!(lines.contains(&"Actions".into()), "{lines:?}");
}
