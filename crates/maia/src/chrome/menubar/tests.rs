use std::collections::HashSet;

use maia_config::Command;
use rune::Shortcut;

use super::plan::{Entry, LEFT_OUT, MENUS, OWN};
use super::{Does, Item, Line};
use crate::tab::Choice;
use crate::tests::Stage;

fn commands(entries: &[Entry], found: &mut Vec<Command>) {
    for entry in entries {
        match *entry {
            Entry::Do(command) | Entry::As(command, _) | Entry::Either(command, _) => {
                found.push(command);
            }
            Entry::More(_, inner) => commands(inner, found),
            Entry::Rule | Entry::FullScreen => {}
        }
    }
}

fn items<'a>(lines: &'a [Line], found: &mut Vec<&'a Item>) {
    for line in lines {
        match line {
            Line::Rule => {}
            Line::Menu(_, inner) => items(inner, found),
            Line::Item(item) => found.push(item),
        }
    }
}

/// Every item of every menu as `stage` has them now.
fn all(stage: &mut Stage) -> Vec<Item> {
    let menus = stage.app().menus_now();
    let mut found = Vec::new();
    for (_, lines) in &menus {
        items(lines, &mut found);
    }
    found.into_iter().cloned().collect()
}

fn of(stage: &mut Stage, command: Command) -> Item {
    let found = all(stage)
        .into_iter()
        .find(|item| item.does == Does::Run(command));
    found.expect("the command has an item")
}

#[test]
fn every_command_stands_in_one_menu_or_is_left_out_for_a_reason() {
    let mut found = Vec::new();
    commands(OWN, &mut found);
    for (_, entries) in MENUS {
        commands(entries, &mut found);
    }
    found.extend(LEFT_OUT);
    for command in Command::ALL {
        let times = found.iter().filter(|one| **one == *command).count();
        assert_eq!(times, 1, "{command:?}");
    }
}

#[test]
fn no_menu_begins_with_a_line_or_has_two_in_a_row() {
    fn look(name: &str, entries: &[Entry]) {
        // The system's own items come before those in these two.
        let is_below = name == "Edit" || name == "Window";
        assert!(is_below || !matches!(entries[0], Entry::Rule), "{name}");
        for two in entries.windows(2) {
            assert!(!matches!(two, [Entry::Rule, Entry::Rule]), "{name}");
        }
        for entry in entries {
            if let Entry::More(name, inner) = entry {
                assert!(!matches!(inner.last(), Some(Entry::Rule)), "{name}");
                look(name, inner);
            }
        }
    }
    for (name, entries) in MENUS {
        look(name, entries);
    }
    look("Maia", OWN);
}

#[test]
fn no_two_items_have_the_same_keys() {
    let mut stage = Stage::new(&["one.txt"]);
    let mut seen = HashSet::new();
    let mut count = 0;
    for keys in all(&mut stage).into_iter().filter_map(|item| item.keys) {
        count += 1;
        assert!(seen.insert(keys.to_string()), "{keys}");
    }
    assert!(count > 20, "only {count} items say their keys");
}

#[test]
fn what_cannot_be_used_now_stays_and_is_grey() {
    let mut stage = Stage::new(&["one.txt", "two/"]);
    let lists =
        |stage: &mut Stage| -> Vec<Does> { all(stage).iter().map(|item| item.does).collect() };
    let before = lists(&mut stage);
    assert!(!of(&mut stage, Command::Back).can);
    assert!(!of(&mut stage, Command::ReopenTab).can);

    stage.go("two");
    assert!(of(&mut stage, Command::Back).can);
    assert_eq!(lists(&mut stage), before);
}

#[test]
fn a_part_of_the_window_is_shown_or_hidden_by_the_same_item() {
    let mut stage = Stage::new(&["one.txt"]);
    let title = |stage: &mut Stage| of(stage, Command::ToggleSidebar).title;
    assert_eq!(title(&mut stage), "Hide Sidebar");
    stage.run(Command::ToggleSidebar);
    assert_eq!(title(&mut stage), "Show Sidebar");
    assert_eq!(of(&mut stage, Command::ToggleSidebar).on, None);
}

#[test]
fn the_whole_screen_is_taken_and_given_back_by_the_same_item() {
    let mut stage = Stage::new(&["one.txt"]);
    let says = |stage: &mut Stage| {
        let mut items = all(stage).into_iter();
        let item = items.find(|item| item.does == Does::FullScreen).unwrap();
        (item.title, item.keys.map(|keys| keys.to_string()))
    };
    let (enter, keys) = says(&mut stage);
    assert_eq!(enter, "Enter Full Screen");
    assert!(keys.is_some_and(|keys| keys.ends_with('F') || keys.ends_with('f')));
    stage.app().menu_bar.is_full = true;
    assert_eq!(says(&mut stage).0, "Exit Full Screen");
}

#[test]
fn what_is_on_has_a_check() {
    let mut stage = Stage::new(&["one.txt"]);
    assert_eq!(of(&mut stage, Command::ToggleHidden).on, Some(false));
    stage.run(Command::ToggleHidden);
    assert_eq!(of(&mut stage, Command::ToggleHidden).on, Some(true));
}

#[test]
fn nothing_can_be_chosen_behind_a_question() {
    let mut stage = Stage::new(&["one.txt"]);
    assert!(of(&mut stage, Command::NewFolder).can);
    stage.run(Command::About);
    assert!(stage.app().is_asking());
    assert!(
        all(&mut stage)
            .iter()
            .all(|item| !item.can || item.does == Does::FullScreen)
    );
}

/// The system shows an item for a moment as it was before the question.
#[test]
fn an_item_that_is_chosen_as_a_question_comes_up_does_nothing() {
    let mut stage = Stage::new(&["one.txt"]);
    stage.select(&["one.txt"]);
    let choose = |stage: &mut Stage, command| {
        let window = &mut stage.window;
        window.update(|app, tx| app.run_from_above(command, tx));
        stage.rest();
    };
    stage.run(Command::DeletePermanent);
    assert!(stage.app().is_asking());
    choose(&mut stage, Command::ToggleHidden);
    choose(&mut stage, Command::Trash);
    assert!(stage.is("one.txt") && stage.app().is_asking());
    assert_eq!(of(&mut stage, Command::ToggleHidden).on, Some(false));
    stage.press("escape");
    stage.rest();
    choose(&mut stage, Command::ToggleHidden);
    assert_eq!(of(&mut stage, Command::ToggleHidden).on, Some(true));
}

#[test]
fn a_quiet_window_has_nothing_new_to_say() {
    let mut stage = Stage::new(&["one.txt"]);
    stage.pause();
    let first = stage.app().menus_now();
    // The pointer and the keyboard come by and nothing is done.
    stage.hover(&stage.item("one.txt"), 1.0);
    stage.run(Command::ToggleHidden);
    assert_ne!(stage.app().menus_now(), first);
    stage.run(Command::ToggleHidden);
    stage.pause();
    assert_eq!(stage.app().menus_now(), first);
}

#[test]
fn keys_are_written_as_the_system_names_them() {
    use maia_config::keys;
    for (text, want) in [
        ("Ctrl+OpenBracket", Some("super+bracketleft")),
        ("Ctrl+Shift+N", Some("shift+super+n")),
        ("Ctrl+Alt+Right", Some("alt+super+right")),
        ("Ctrl+Backtick", Some("super+backquote")),
        // By themselves they mean something else in a field.
        ("Space", None),
        ("F5", None),
        ("Alt+Left", None),
        // No key of every keyboard.
        ("Ctrl+Plus", None),
    ] {
        let binding = keys::parse(text).unwrap();
        let keys = super::equivalent(binding[0]);
        assert_eq!(
            keys,
            want.map(|want| want.parse::<Shortcut>().unwrap()),
            "{text}"
        );
    }
}

/// The menus go by short ways to what a press does, for they ask all the time.
#[test]
fn a_bookmark_is_said_as_it_is_made() {
    maia_testkit::cases(40, |dice| {
        let mut stage = Stage::new(&["a.txt", "b.txt", "one/", "two/"]);
        for _ in 0..4 {
            let names = ["a.txt", "b.txt", "one", "two"];
            let chosen: Vec<&str> = names.into_iter().filter(|_| dice.below(2) == 0).collect();
            stage.select(&chosen);
            if dice.below(2) == 0 {
                stage.run(Command::ToggleBookmark);
            }
            let app = stage.app();
            let folders = app.to_bookmark();
            assert_eq!(app.can(Command::ToggleBookmark), !folders.is_empty());
            let on = app.is_bookmarked(&folders);
            assert_eq!(app.is_on(Command::ToggleBookmark), Some(on), "{chosen:?}");
            let does = if on {
                "Remove Bookmark"
            } else {
                "Add Bookmark"
            };
            assert_eq!(of(&mut stage, Command::ToggleBookmark).title, does);
        }
    });
}

/// The menus are looked at several times a second, and nearly every command asks for what is chosen.
#[test]
fn what_is_chosen_is_put_in_order_once_for_all_the_menus() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt"]);
    stage.run(Command::SelectAll);
    let app = stage.app();
    let plain = app.menus_now();
    let before = Choice::looks();
    assert_eq!(app.menus_at_once(), plain);
    assert_eq!(Choice::looks(), before + 1);
}
