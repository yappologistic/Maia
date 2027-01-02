use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};

use maia_config::keys::Keymap;
use maia_config::settings::CharKeyAction;
use rune::{A11yAuditOptions, PhysicalInput, PhysicalKeyCode};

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
    stage.app().keymap = Keymap::new(&stage.app().settings.hotkeys.clone());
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
    // Not every system comes with keys like these.
    let own = [
        ("view_tree", "Ctrl+Shift+2"),
        ("view_details", "Ctrl+Shift+1"),
    ];
    let own = own.map(|(command, keys)| (command.to_owned(), vec![keys.to_owned()]));
    stage.app().keymap = Keymap::new(&own.into());
    let mut hold = |key, sign, base| {
        let held = Stage::mods_of("ctrl shift");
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

/// The least width and height of what can be pressed in the style of macOS, in points. Every other
/// style has the 24 of WCAG 2.5.8, which the audit asks for by itself. Apple asks for less on a Mac,
/// "Minimum control size: macOS 20x20 pt", and rows in the Finder are as high as that:
/// <https://developer.apple.com/design/human-interface-guidelines/accessibility#Mobility>.
const LEAST_OF_MAC: f32 = 20.0;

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
        // Return does what a question means, or nothing. At the button in the corner it would close
        // the question as if it were answered.
        let asks = elements
            .iter()
            .any(|el| el.role == "alertdialog" && !el.exiting);
        let focused = elements.iter().find(|el| el.focused);
        let at = focused.and_then(|el| el.key.as_deref()).unwrap_or_default();
        if asks && at.ends_with("/close") {
            writeln!(wrong, "{name} {size:?}: the keyboard begins at {at}").unwrap();
        }
        let asked = if stage.app().look.is_mac() {
            A11yAuditOptions::new().min_target_size(LEAST_OF_MAC)
        } else {
            A11yAuditOptions::new()
        };
        for issue in stage.window.a11y_audit_with(&asked) {
            let on = issue.key.unwrap_or_default();
            // A line of code is as high as code is, and keys go through the lines too.
            if on.contains("/line/") {
                continue;
            }
            // A task in a document is read, not ticked, like the rest of it.
            let is_task = on == "control" && issue.detail.ends_with("check-box is not focusable");
            if is_task && name.starts_with("look-") {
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

/// What the tab in front shows: where, whether everything below is listed, and the smart folder.
fn here(stage: &Stage) -> (PathBuf, bool, Option<String>) {
    let tab = stage.window.state.tab();
    let smart = tab.smart.as_ref().map(|smart| smart.name.clone());
    (tab.path.clone(), tab.flat, smart)
}

#[test]
fn back_leads_to_where_one_was_and_forward_there_again() {
    let mut stage = Stage::new(&["in/deep/a.txt", "in/b.txt"]);
    stage.go("in");
    let folder = here(&stage);
    stage.run(Command::ToggleFlatten);
    let below = here(&stage);
    assert_eq!((&below.0, below.1), (&folder.0, true));
    stage.run(Command::Timeline);
    let found = here(&stage);
    assert_eq!(found.2.as_deref(), Some("Timeline"));
    let order = stage.app().tab().settings.clone();
    stage.run(Command::Home);
    let home = here(&stage);
    for was in [&found, &below, &folder, &home] {
        stage.run(Command::Back);
        assert_eq!(&here(&stage), was);
        if was == &found {
            assert_eq!(stage.app().tab().settings, order, "its own look came along");
        }
    }
    for next in [&folder, &below, &found, &home] {
        stage.run(Command::Forward);
        assert_eq!(&here(&stage), next);
    }
    assert!(!stage.app().can(Command::Forward));
}

#[test]
fn back_to_a_smart_folder_finds_what_it_is_to_find_now() {
    let mut stage = Stage::new(&["in/one.txt", "in/two.md"]);
    let root = stage.path("in");
    let smart = maia_fs::smart::SmartFolder {
        name: "Texts".into(),
        root,
        query: "one".into(),
        ..Default::default()
    };
    stage.app().keep_smart(smart);
    stage.sees("one.txt");
    stage.run(Command::Home);
    let mut kept = stage.app().saved.smart[0].clone();
    kept.query = "two".into();
    stage.app().keep_smart(kept);
    stage.run(Command::Back);
    stage.sees("two.md");
    assert!(!stage.shows("one.txt"));
}

#[test]
fn up_from_a_list_of_everything_below_is_the_folder_and_back_the_list_again() {
    let mut stage = Stage::new(&["in/deep/a.txt", "in/b.txt"]);
    stage.go("in");
    let folder = here(&stage);
    for list in [Command::ToggleFlatten, Command::Timeline] {
        stage.run(list);
        let below = here(&stage);
        assert!(below.1);
        stage.run(Command::Up);
        assert_eq!(here(&stage), (below.0.clone(), false, None));
        stage.run(Command::Back);
        assert_eq!(here(&stage), below);
        stage.run(Command::Back);
        assert_eq!(here(&stage), folder);
    }
    stage.run(Command::Up);
    assert_eq!(here(&stage).0, stage.path(""));
}

#[test]
fn a_list_of_everything_below_opened_and_closed_again_leaves_no_steps() {
    let mut stage = Stage::new(&["in/deep/a.txt", "in/b.txt"]);
    stage.go("in");
    let behind = |stage: &mut Stage| stage.app().tab().past.behind().count();
    let before = behind(&mut stage);
    for _ in 0..3 {
        stage.run(Command::ToggleFlatten);
        assert_eq!(behind(&mut stage), before + 1);
        stage.run(Command::ToggleFlatten);
        assert_eq!(behind(&mut stage), before);
    }
}

#[test]
fn a_tab_or_a_panel_made_from_one_shows_the_same() {
    let mut stage = Stage::new(&["in/deep/a.txt", "in/b.txt"]);
    stage.go("in");
    for list in [Command::Timeline, Command::ToggleFlatten] {
        stage.go("in");
        stage.run(list);
        let shown = here(&stage);
        for another in [Command::DuplicateTab, Command::SplitRight] {
            stage.run(another);
            assert_eq!(here(&stage), shown, "{another:?}");
            // The way back of a new tab begins with it.
            assert!(!stage.app().can(Command::Back));
        }
        stage.run(Command::ClosePanel);
    }
}

struct Side;

impl crate::page::Page for Side {
    fn title(&self) -> String {
        "Side".into()
    }

    fn icon(&self) -> &'static rune::Icon {
        &maia_ui::icons::CLOCK
    }

    fn stands_aside(&self) -> bool {
        true
    }

    fn goes_along(&self, place: &Path) -> bool {
        place.ends_with("in") || place.ends_with("deep")
    }

    fn view(&self, app: &App, panel: &crate::panel::Panel, room: [f32; 2]) -> rune::El {
        rune::col()
            .size(room[0], room[1])
            .children(crate::page::buttons(app, panel.id))
            .child(rune::text("A page"))
    }
}

/// A window on `in`, with a page that can stand beside the list.
fn beside(size: (f32, f32)) -> Stage {
    let mut stage = Stage::sized(size, &["in/a.txt", "in/b.txt", "in/deep/c.txt"]);
    stage.go("in");
    stage.window.update(|app, _| app.open_page(Side));
    stage.rest();
    stage
}

#[test]
fn a_page_stands_beside_the_list_where_there_is_room_and_over_it_elsewhere() {
    let both = |stage: &Stage| (stage.shows("A page"), stage.shows("a.txt"));
    let mut stage = beside((1100.0, 700.0));
    assert_eq!(both(&stage), (true, true));
    assert_eq!(stage.window.state.title_of(stage.window.state.tab()), "in");
    // The whole panel at a key, and at a button.
    stage.press("ctrl shift i");
    assert_eq!(both(&stage), (true, false));
    let id = stage.app().panels.active();
    stage.click(&format!("page/{id}/wide"));
    assert_eq!(both(&stage), (true, true));
    stage.press("escape");
    assert_eq!(both(&stage), (false, true));

    let mut stage = beside((560.0, 700.0));
    assert_eq!(both(&stage), (true, false));
    assert!(!stage.app().can(Command::WidenPage));
    stage.press("escape");
    assert_eq!(both(&stage), (false, true));
}

#[test]
fn a_list_stays_where_it_is_when_something_comes_beside_it_or_over_it() {
    let names: Vec<String> = (0..200).map(|n| format!("{n:03}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::sized((1100.0, 700.0), &names);
    stage.press("end");
    let last = |stage: &Stage| stage.shows("199.txt");
    assert!(last(&stage));
    stage.run(Command::ToggleInspector);
    assert!(last(&stage), "with a preview");
    stage.window.update(|app, _| app.open_page(Side));
    stage.rest();
    assert!(last(&stage) && stage.shows("A page"));
    stage.press("ctrl shift i");
    stage.press("ctrl shift i");
    assert!(last(&stage), "after a page had everything");
    stage.window.update(|app, _| app.open_page(Blank));
    stage.rest();
    stage.press("escape");
    assert!(last(&stage), "after another stood over it");
}

#[test]
fn keys_are_for_the_list_or_for_the_page_beside_it() {
    let mut stage = beside((1100.0, 700.0));
    // The page has them when it opens, and then nothing is done to a file.
    stage.press("ctrl a");
    stage.press("delete");
    assert_eq!(stage.names().len(), 3);
    stage.press("tab");
    stage.press("down");
    stage.press("down");
    assert_eq!(stage.chosen(), ["a.txt"]);
    assert!(stage.app().can(Command::Trash));
    stage.press("shift tab");
    assert!(!stage.app().can(Command::Trash));
    let b = stage.item("b.txt");
    stage.click(&b);
    assert_eq!(stage.chosen(), ["b.txt"]);
    assert!(stage.app().can(Command::Trash));
    // Escape is for the list now, and leaves the page alone.
    stage.press("escape");
    assert!(stage.chosen().is_empty() && stage.shows("A page"));
}

#[test]
fn a_page_beside_the_list_goes_along_as_far_as_it_says() {
    let mut stage = beside((1100.0, 700.0));
    stage.go("in/deep");
    assert!(stage.shows("A page") && stage.shows("c.txt"));
    stage.go("");
    assert!(!stage.shows("A page"));
    // The preview takes its place, and gives it back.
    stage.go("in");
    stage.window.update(|app, _| app.open_page(Side));
    stage.run(Command::ToggleInspector);
    assert!(!stage.shows("A page") && stage.app().panels.now().inspector);
}

#[test]
fn what_is_said_stands_in_the_middle_of_the_files() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.app().notices.say("Done");
    let mut middles = || {
        stage.rest();
        let app = stage.app();
        let files = app.frame((1000.0, 700.0)).files;
        let key = format!("notice/{}", app.notices.all()[0].id);
        let [x, _, wide, _] = stage.rect(&key);
        let middles = [x + wide / 2.0, files.x + files.w / 2.0];
        stage.run(Command::ToggleSidebar);
        middles
    };
    let [beside, alone] = [middles(), middles()];
    assert!((beside[0] - beside[1]).abs() < 1.0, "{beside:?}");
    assert!((alone[0] - alone[1]).abs() < 1.0, "{alone:?}");
    assert!(beside[0] > alone[0] + 50.0);
}

#[test]
fn news_wait_for_whoever_is_in_another_window() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.window.window_focus(false);
    stage.app().say_updated("9.9.9");
    stage.rest();
    stage.window.frame(120.0);
    assert!(stage.shows("Maia is updated to 9.9.9"));
    stage.window.window_focus(true);
    stage.rest();
    assert!(stage.shows("Maia is updated to 9.9.9"));
    stage.window.frame(60.0);
    assert!(!stage.shows("Maia is updated to 9.9.9"));
}
