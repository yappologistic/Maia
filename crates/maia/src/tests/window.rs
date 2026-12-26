use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use maia_config::settings::CharKeyAction;
use rune::{PhysicalInput, PhysicalKeyCode};

use super::*;
use crate::list::Mode;
use crate::scenes;

/// Wide, narrow, and the smallest there is.
const SIZES: [(f32, f32); 3] = [(1180.0, 760.0), (640.0, 480.0), (420.0, 320.0)];

const FILES: &[&str] = &[
    "Documents/a.txt",
    "Documents/b.md",
    "Pictures/one.png",
    "Projects/lamp/main.rs",
    "Music/",
];

#[test]
fn letters_over_the_list_do_what_the_settings_say() {
    let files = ["alder.txt", "birch.txt", "cedar.txt"];
    let mut stage = Stage::new(&files);
    // Together, before the field is there, and more of them once it is.
    stage.write("ir");
    stage.write("c");
    assert_eq!(stage.names(), ["birch.txt"]);
    let mut stage = Stage::new(&files);
    stage.app().settings.hotkeys = [("new_folder".to_owned(), vec!["C".to_owned()])].into();
    stage.app().keymap = maia_config::Keymap::new(&stage.app().settings.hotkeys.clone());
    stage.app().settings.char_key_action = CharKeyAction::Jump;
    stage.write("c");
    assert_eq!(stage.names().len(), 3);
    let cursor = stage.app().tab().choice.cursor.unwrap();
    assert!(
        stage
            .app()
            .tab()
            .path_of(cursor)
            .unwrap()
            .ends_with("cedar.txt")
    );
    stage.app().settings.char_key_action = CharKeyAction::TriggerHotkey;
    stage.write("c");
    assert_eq!(stage.names().len(), 4);
}

#[test]
fn keys_with_shift_are_known_by_what_they_type_without_it() {
    let mut stage = Stage::new(&["a.txt"]);
    let mut hold = |key, sign, base| {
        let held = Mods {
            ctrl: true,
            cmd: true,
            shift: true,
            ..Mods::default()
        };
        let press = PhysicalInput::Key {
            key,
            mods: held,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        };
        let heard = KeyEvent {
            key: Key::Command(sign),
            mods: held,
        };
        stage.window.physical_key_input(press, heard, Some(base));
        stage.rest();
        stage.app().tab().mode()
    };
    // An American keyboard, and a German one.
    assert_eq!(hold(PhysicalKeyCode::Digit2, '@', '2'), Mode::Tree);
    assert_eq!(hold(PhysicalKeyCode::Digit1, '!', '1'), Mode::Details);
    assert_eq!(hold(PhysicalKeyCode::Digit2, '"', '2'), Mode::Tree);
}

/// What is wrong with a scene, in a line each.
fn wrong_with(name: &str, scene: fn(&mut App)) -> String {
    let mut wrong = String::new();
    for size in SIZES {
        let mut stage = if name.starts_with("git-") {
            Stage::prepared(size, FILES, git::with_git)
        } else {
            Stage::sized(size, FILES)
        };
        stage.window.update(|app, _| scene(app));
        stage.rest();
        let elements = stage.window.elements();
        let texts = elements.iter().filter(|el| el.text.is_some()).count();
        if texts < 8 {
            writeln!(wrong, "{name} {size:?}: only {texts} words").unwrap();
        }
        for issue in stage.window.a11y_audit() {
            let on = issue.key.unwrap_or_default();
            // A line of code is as high as code is, and keys go through the lines too.
            if on.contains("/line/") {
                continue;
            }
            writeln!(wrong, "{name} {size:?} {on}: {}", issue.detail).unwrap();
        }
    }
    wrong
}

#[test]
fn every_scene_is_drawn_and_can_be_read_out() {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut wrong = String::new();
        while let Some((name, scene)) = scenes::ALL.get(next.fetch_add(1, Ordering::Relaxed)) {
            wrong += &wrong_with(name, *scene);
        }
        wrong
    };
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let wrong: String = std::thread::scope(|scope| {
        let all: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        all.into_iter().map(|one| one.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
fn the_keys_move_through_the_list() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt", "d/"]);
    assert_eq!(stage.names(), ["d", "a.txt", "b.txt", "c.txt"]);
    stage.press("down");
    assert_eq!(stage.chosen(), ["d"]);
    stage.press("down");
    stage.press("shift down");
    assert_eq!(stage.chosen(), ["a.txt", "b.txt"]);
    stage.press("end");
    assert_eq!(stage.chosen(), ["c.txt"]);
    stage.press("home");
    stage.press("enter");
    let inside = stage.path("d");
    assert_eq!(stage.app().tab().path, inside);
}

#[test]
fn escape_undoes_one_thing_at_a_time() {
    let mut stage = Stage::new(&["ab.txt", "ac.txt", "x.txt"]);
    stage.app().tab_mut().set_filter("a");
    stage.rest();
    assert_eq!(stage.names(), ["ab.txt", "ac.txt"]);
    stage.press("down");
    stage.press("escape");
    assert_eq!((stage.names().len(), stage.chosen().len()), (3, 1));
    stage.press("escape");
    assert_eq!(stage.chosen(), [] as [&str; 0]);
}

struct Blank;

impl crate::page::Page for Blank {
    fn title(&self) -> String {
        "Blank".into()
    }

    fn icon(&self) -> &'static rune::Icon {
        &maia_ui::icons::CLOCK
    }

    fn view(&self, _: &App, _: &crate::panel::Panel, room: [f32; 2]) -> rune::El {
        rune::el()
            .size(room[0], room[1])
            .child(rune::text("A page"))
    }
}

#[test]
fn a_page_stands_in_place_of_the_list_until_escape_or_another_place() {
    let mut stage = Stage::new(&["a.txt", "d/"]);
    let list = |stage: &Stage| stage.shows("a.txt");
    stage.window.update(|app, _| app.open_page(Blank));
    stage.rest();
    assert!(stage.shows("A page") && !list(&stage));
    // Keys of the list and letters do nothing to what is not seen.
    stage.press("down");
    stage.press("a");
    assert!(stage.chosen().is_empty() && stage.app().page_as::<Blank>().is_some());
    stage.press("escape");
    assert!(!stage.shows("A page") && list(&stage));

    stage.window.update(|app, _| app.open_page(Blank));
    let inside = stage.path("d");
    stage.window.update(|app, _| {
        let id = app.panels.active();
        app.go(id, crate::tab::Moment::new(inside.clone()));
    });
    stage.rest();
    assert!(!stage.shows("A page"));
}

#[test]
fn the_keyboard_begins_at_the_first_item_of_a_folder() {
    let mut stage = Stage::new(&["in/deep/a.txt", "in/zoo/"]);
    let ringed = |stage: &Stage, name: &str| {
        let tab = stage.window.state.tab();
        let mut items = tab.view.items.iter();
        let id = items.find(|id| tab.item(**id).unwrap().text() == name);
        tab.choice.shows_cursor(&tab.view, *id.unwrap())
    };
    stage.go("in");
    assert!(ringed(&stage, "deep") && !ringed(&stage, "zoo"));
    // Nothing is chosen, so nothing can be done to it but to open it.
    assert_eq!(stage.chosen(), [] as [String; 0]);
    assert!(!stage.app().can(Command::Trash));
    stage.press("down");
    assert_eq!(stage.chosen(), ["deep"]);
    stage.go("");
    stage.go("in");
    stage.press("enter");
    assert_eq!(stage.window.state.tab().path, stage.path("in/deep"));
    // Back again it is where it was left.
    stage.run(Command::Back);
    stage.press("end");
    stage.press("enter");
    stage.run(Command::Back);
    assert_eq!(stage.chosen(), ["zoo"]);
}

#[test]
fn back_and_up_leave_the_list_of_everything_below_first() {
    let mut stage = Stage::new(&["in/deep/a.txt"]);
    let here = |stage: &Stage| {
        let tab = stage.window.state.tab();
        (tab.path.clone(), tab.flat)
    };
    let within = stage.path("in");
    for command in [Command::Back, Command::Up] {
        stage.go("in");
        stage.run(Command::ToggleFlatten);
        assert_eq!(here(&stage), (within.clone(), true));
        assert!(stage.app().can(command));
        stage.run(command);
        assert_eq!(here(&stage), (within.clone(), false));
        stage.run(command);
        assert_eq!(here(&stage), (stage.path(""), false));
    }
    // A smart folder is left for where it was opened from.
    stage.go("in");
    stage.run(Command::Timeline);
    assert!(stage.app().tab().smart.is_some());
    stage.run(Command::Back);
    assert_eq!(here(&stage), (within, false));
    stage.run(Command::Timeline);
    stage.run(Command::Up);
    assert_eq!(here(&stage), (stage.path(""), false));
}

/// A file manager answers at once: what a key does is on the screen whole in the next picture.
/// Only what has to be read can come after that, a thing at a time. What glides takes ten or more.
#[test]
fn nothing_goes_on_moving_after_a_key_or_under_the_pointer() {
    let names: Vec<String> = (10..99).map(|n| format!("{n}/a.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&names);
    let keys = "down, end, home, shift end, ctrl a, escape, ctrl shift 5, right, end, \
        ctrl shift 1, ctrl i, down, ctrl i, ctrl t, ctrl w, ctrl p, a, escape, ctrl shift p, \
        down, escape, ctrl b, ctrl b, f1, escape, f2, escape, enter, alt up, ctrl j, ctrl j";
    for key in keys.split(", ") {
        stage.strike(key);
        assert!(pictures(&mut stage) <= 3, "it goes on after {key}");
        stage.rest();
    }
    for at in [(300.0, 200.0), (300.0, 240.0), (60.0, 200.0), (300.0, 20.0)] {
        stage.window.pointer_move(at.0, at.1);
        assert!(
            pictures(&mut stage) <= 1,
            "it fades with the pointer at {at:?}"
        );
    }
}

/// How many pictures that differ are drawn within a quarter of a second. Bars that show how far
/// a list is come and go by themselves.
fn pictures(stage: &mut Stage) -> usize {
    let mut last = HashMap::new();
    let mut count = 0;
    for _ in 0..15 {
        stage.window.frame(FRAME);
        let all = stage.window.elements().into_iter();
        let all = all.filter(|el| !el.path.contains("/scroll-bar"));
        let now = all.map(|el| (el.path, (el.rect, el.effective_fill, el.layer_opacity)));
        let now: HashMap<_, _> = now.collect();
        if now != last {
            count += 1;
        }
        last = now;
    }
    count
}
