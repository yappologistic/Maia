//! The tour, what is new, and what Maia is.

use std::path::Path;

use maia_base::can;
use maia_config::settings::Startup;
use maia_config::{Command, Keymap};

use super::Stage;
use crate::app::App;
use crate::start::VERSION;
use crate::welcome::{PLAY, Step, TASKS, Tour, VERSIONS, WhatsNew};

fn is_open(stage: &mut Stage) -> bool {
    stage.app().dialog_ref::<Tour>().is_some()
}

fn tells_news(stage: &mut Stage) -> bool {
    stage.app().dialog_ref::<WhatsNew>().is_some()
}

fn press(stage: &mut Stage, role: &str, label: &str) {
    let path = stage.called(role, label);
    stage.click(&path);
}

/// The key of what has the keyboard.
fn focused(stage: &Stage) -> String {
    let all = stage.window.elements();
    let focused = all.iter().find(|el| el.focused && !el.exiting);
    let key = focused.and_then(|el| el.key.clone());
    key.unwrap_or_default()
}

/// The step that a person who hears the window is told they are at.
fn step(stage: &Stage) -> String {
    let all = stage.window.elements();
    let mut tabs = all.iter().filter(|el| el.role == "tab" && !el.exiting);
    let at = tabs.find(|el| el.item_selected);
    at.and_then(|el| el.label.clone()).unwrap_or_default()
}

/// A window with the tour at this step.
fn at(step: Step) -> Stage {
    at_in((1100.0, 720.0), step)
}

fn at_in(size: (f32, f32), step: Step) -> Stage {
    let mut stage = Stage::sized(size, &["a.txt", "Pictures/"]);
    stage.run(Command::Welcome);
    for _ in Step::ALL.iter().take_while(|it| **it != step) {
        stage.click("tour/next");
    }
    stage
}

/// What of the four things is done.
fn done(stage: &mut Stage) -> [bool; 4] {
    let tour = stage.app().dialog_ref::<Tour>();
    tour.map(Tour::done).unwrap_or_default()
}

/// All that is in the real home folder, and what the real window shows.
fn real(stage: &mut Stage) -> (Vec<String>, String, usize, usize) {
    let mut names = Vec::new();
    let mut open = vec![stage.path("")];
    while let Some(folder) = open.pop() {
        for item in std::fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            names.push(path.display().to_string());
            if path.is_dir() {
                open.push(path);
            }
        }
    }
    names.sort();
    let app = stage.app();
    let at = format!("{:?}", app.tab().at());
    let panels = app.panels.count();
    (names, at, panels, stage.trashed())
}

#[test]
fn keys_alone_lead_through_the_tour_and_set_what_is_chosen() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Welcome);
    assert!(stage.shows("Welcome to Maia"));
    assert_eq!(step(&stage), "Welcome");
    stage.press("enter");
    assert_eq!(step(&stage), "Make it yours");
    // Tab leads from the buttons on and around to each choice, and arrows choose.
    let reach = |stage: &mut Stage, key: &str| {
        for _ in 0..40 {
            if focused(stage).starts_with(key) {
                return;
            }
            stage.press("tab");
        }
        panic!("Tab does not lead to {key}");
    };
    reach(&mut stage, "tour/theme/");
    stage.press("right");
    let theme = stage.app().settings.theme.clone();
    assert_ne!(theme, maia_config::Settings::default().theme);
    reach(&mut stage, "tour/Animations");
    let moves = stage.app().settings.animations;
    stage.press("space");
    assert_ne!(stage.app().settings.animations, moves);
    reach(&mut stage, "tour/next");
    stage.press("enter");
    assert_eq!(step(&stage), "How it behaves");
    reach(&mut stage, "tour/Show hidden files");
    stage.press("space");
    assert!(stage.app().settings.show_hidden);
    reach(&mut stage, "tour/next");
    stage.press("enter");
    assert_eq!(step(&stage), "Try it");
    assert_eq!(focused(&stage), PLAY);
    reach(&mut stage, "tour/task/0");
    reach(&mut stage, "tour/back");
    reach(&mut stage, "tour/next");
    stage.press("enter");
    assert_eq!(step(&stage), "Ready");
    stage.press("enter");
    assert!(!is_open(&mut stage));
    // Who saw all of it needs no word on how to find it.
    assert!(!stage.shows("in the command palette shows it again"));
}

#[test]
fn what_the_tour_sets_is_what_options_sets() {
    let mut stage = at(Step::Look);
    press(&mut stage, "radio", "Graphite");
    assert_eq!(stage.app().settings.theme, "Graphite");
    press(&mut stage, "radio", "Roomy");
    let set = &stage.app().settings;
    assert!((set.spacing - 1.25).abs() < 0.001 && (set.font_size - 14.0).abs() < 0.001);
    press(&mut stage, "button", "All Themes…");
    assert!(!stage.labels("radio").is_empty() || !stage.labels("option").is_empty());
    stage.press("escape");
    assert!(is_open(&mut stage), "one comes back to the tour");
    stage.click("tour/next");
    press(&mut stage, "radio", "One click");
    press(&mut stage, "switch", "One click for folders only");
    let set = &stage.app().settings;
    assert!(set.single_click && set.single_click_folders_only);
    press(&mut stage, "radio", "Never");
    assert_eq!(
        stage.app().settings.thumbnails,
        maia_config::settings::ThumbMode::Never
    );
}

#[test]
fn hidden_files_come_into_the_small_window_as_they_are_chosen() {
    let mut stage = at(Step::Behave);
    stage.app().settings.animations = false;
    stage.app().settings_changed();
    stage.rest();
    assert!(!stage.shows(".config") && !stage.shows(".album"));
    press(&mut stage, "switch", "Show hidden files");
    assert!(stage.shows(".config") || stage.shows(".album"));
}

#[test]
fn any_step_is_a_press_away() {
    for size in [(1100.0, 720.0), (700.0, 500.0), (420.0, 320.0)] {
        let mut stage = at_in(size, Step::Welcome);
        if size.0 < 800.0 {
            stage.click("tour/next");
        }
        for name in ["Try it", "Make it yours", "Ready", "How it behaves"] {
            press(&mut stage, "tab", name);
            assert_eq!(step(&stage), name, "{size:?}");
        }
    }
}

#[test]
fn a_theme_is_seen_in_the_whole_window_while_the_hand_is_at_it() {
    let mut stage = at(Step::Look);
    let (own, night) = (stage.app().look.colors, maia_theme::by_id("Night").colors());
    assert_ne!(own, night);
    let card = stage.called("radio", "Night");
    stage.hover(&card, 0.1);
    assert_eq!(stage.app().look.colors, night);
    // Looking is not choosing, also when one goes on from there.
    stage.press("right");
    assert_eq!(step(&stage), "How it behaves");
    assert_eq!(stage.app().look.colors, own);
    assert_ne!(stage.app().settings.theme, "Night");
}

/// Goes to a folder, runs a command, copies across and looks into a file, by these keys.
fn do_all(stage: &mut Stage, [goes, palette, split, copy, looks]: [&str; 5]) {
    assert_eq!(done(stage), [false; 4]);
    stage.press(goes);
    stage.write("norw");
    assert!(stage.shows("Norway"));
    stage.press("enter");
    assert_eq!(done(stage), [true, false, false, false]);
    stage.press(palette);
    stage.write("dupl");
    stage.press("enter");
    assert_eq!(done(stage), [true, true, false, false]);
    for key in split.split(", ") {
        stage.press(key);
    }
    assert_eq!(done(stage), [true, true, false, false], "nothing is copied");
    stage.press(copy);
    assert_eq!(done(stage), [true, true, true, false]);
    stage.press(looks);
    assert_eq!(done(stage), [true; 4]);
    assert!(stage.shows("That is most of it"));
}

/// As they come. The one that copies across is another on Windows.
const OWN: [&str; 5] = ["ctrl p", "ctrl shift p", "ctrl shift s", "", "space"];

#[test]
fn each_thing_to_try_is_done_with_its_keys_and_nothing_real_is_touched() {
    let mut stage = at(Step::Try);
    let was = real(&mut stage);
    // As they come on every system, by the names that the keymap has here.
    let copy = stage.app().keymap.first(Command::CopyToOther).unwrap();
    let copy = maia_config::keys::write(copy)
        .to_lowercase()
        .replace('+', " ");
    do_all(&mut stage, [OWN[0], OWN[1], OWN[2], &copy, OWN[4]]);
    // What would lose files in the real window does so to the made-up ones alone.
    stage.press("delete");
    assert!(stage.shows(&format!("to the {}", maia_base::words::BIN)));
    stage.press("ctrl z");
    assert!(stage.shows("All is as it was"));
    for key in [
        "delete", "ctrl z", "ctrl c", "ctrl v", "ctrl n", "ctrl t", "f2",
    ] {
        stage.press(key);
        assert!(is_open(&mut stage), "{key}");
    }
    assert_eq!(real(&mut stage), was);
    assert_eq!(stage.copied(), "");
    stage.press("tab");
    stage.press("ctrl p");
    assert!(is_open(&mut stage));
    assert_eq!(real(&mut stage), was);
}

#[test]
fn the_keys_of_this_person_are_the_ones_that_work() {
    let mut stage = Stage::sized((1100.0, 720.0), &["a.txt"]);
    let own = [
        ("goto", "Ctrl+G"),
        ("palette", "Alt+X"),
        ("split_right", "Ctrl+K, S"),
        ("copy_to_other_panel", "Ctrl+J"),
        ("toggle_inspector", "Ctrl+L"),
    ];
    let own = own.map(|(id, keys)| (id.to_owned(), vec![keys.to_owned()]));
    stage.app().settings.hotkeys = own.into();
    stage.app().keymap = Keymap::new(&stage.app().settings.hotkeys.clone());
    stage.run(Command::Welcome);
    press(&mut stage, "tab", "Try it");
    stage.press("ctrl p");
    assert!(
        !stage.shows("A few letters of a folder…"),
        "that key is free now"
    );
    do_all(
        &mut stage,
        ["ctrl g", "alt x", "ctrl k, s", "ctrl j", "ctrl l"],
    );
}

#[test]
fn the_mouse_does_each_thing_too() {
    let mut stage = at(Step::Try);
    let was = real(&mut stage);
    stage.click("little/field");
    stage.click("little/found/0");
    assert_eq!(done(&mut stage), [true, false, false, false]);
    stage.click("tour/task/1");
    stage.click("little/found/0");
    assert!(done(&mut stage)[1]);
    stage.click("tour/task/2");
    assert!(!done(&mut stage)[2], "a press is the next step of it");
    stage.click("tour/task/2");
    assert!(done(&mut stage)[2]);
    assert!(stage.shows("Undo"));
    stage.click("little/undo");
    assert!(stage.shows("All is as it was"));
    stage.click("tour/task/3");
    assert_eq!(done(&mut stage), [true; 4]);
    assert_eq!(real(&mut stage), was);
}

#[test]
fn a_press_opens_there_as_it_does_in_the_real_window() {
    let shows_camera = |stage: &Stage| stage.shows("sunset.jpg");
    let mut stage = at(Step::Try);
    let row = stage.at("little/0/0");
    stage.click("little/0/0");
    assert!(!shows_camera(&stage), "one press chooses");
    stage.pause();
    stage.double_click(row);
    assert!(shows_camera(&stage));

    let mut stage = at(Step::Try);
    stage.app().settings.single_click = true;
    stage.click("little/0/0");
    assert!(shows_camera(&stage));
}

#[test]
fn it_is_said_whether_the_small_window_has_the_keys() {
    let (has, has_not) = ("Your keys work here", "Press the small window");
    // As one comes to it, with nothing pressed yet.
    let mut stage = Stage::sized((1100.0, 720.0), &["a.txt"]);
    stage.window.update(|app, _| {
        app.soon(|app, tx| {
            app.show(Tour::at(Step::Try, app));
            tx.focus_when_shown(Step::Try.first(), false);
        });
    });
    for _ in 0..5 {
        stage.window.frame(0.0);
        assert!(stage.shows(has) && !stage.shows(has_not));
    }
    assert_eq!(focused(&stage), PLAY);
    assert!(stage.shows(has) && !stage.shows(has_not));
    stage.press("tab");
    assert_ne!(focused(&stage), PLAY);
    assert!(stage.shows(has_not) && !stage.shows(has));
    stage.click(PLAY);
    assert!(stage.shows(has) && !stage.shows(has_not));
}

#[test]
fn escape_closes_what_is_open_there_first_and_then_the_tour() {
    let mut stage = at(Step::Try);
    stage.press("ctrl p");
    stage.press("escape");
    assert!(is_open(&mut stage));
    stage.press("escape");
    assert!(!is_open(&mut stage));
    // Who opened it knows where it is.
    assert!(!stage.shows("in the command palette shows it again"));
}

/// Nobody does anything for so long.
fn wait(stage: &mut Stage, seconds: f64) {
    for _ in 0..(seconds * 10.0) as usize {
        stage.window.frame(0.1);
    }
}

const SHOWN: &str = "This is how it goes";

#[test]
fn who_waits_is_shown_how_it_goes_a_few_times() {
    let mut stage = at(Step::Try);
    assert!(!stage.shows(SHOWN));
    wait(&mut stage, 6.0);
    assert!(stage.shows(SHOWN));
    assert_eq!(done(&mut stage), [false; 4], "a film does nothing for them");
    wait(&mut stage, 40.0);
    assert!(!stage.shows(SHOWN));
    assert!(!stage.window.animating(), "nothing goes on by itself then");
}

#[test]
fn who_has_begun_is_not_shown_how_it_goes() {
    for key in ["down", "ctrl shift s", "escape"] {
        let mut stage = at(Step::Try);
        wait(&mut stage, 6.0);
        assert!(stage.shows(SHOWN));
        stage.press(key);
        assert!(!stage.shows(SHOWN), "{key} ends it");
        assert!(is_open(&mut stage), "{key} ends nothing else");
        wait(&mut stage, 30.0);
        assert!(!stage.shows(SHOWN), "{key}: what they did stays in sight");
    }
    let mut stage = at(Step::Try);
    stage.click("tour/task/3");
    wait(&mut stage, 30.0);
    assert!(!stage.shows(SHOWN) && stage.shows("lake.jpg"));
}

#[test]
fn escape_ends_what_is_shown_wherever_the_keyboard_is() {
    let mut stage = at(Step::Try);
    stage.press("tab");
    assert_ne!(focused(&stage), PLAY);
    wait(&mut stage, 6.0);
    assert!(stage.shows(SHOWN));
    stage.press("escape");
    assert!(is_open(&mut stage) && !stage.shows(SHOWN));
    stage.press("escape");
    assert!(!is_open(&mut stage));
}

#[test]
fn what_is_shown_ends_as_soon_as_the_hand_moves_or_presses() {
    let mut stage = at(Step::Try);
    let [x, y, w, h] = stage.rect(PLAY);
    let (mut x, y) = (x + w * 0.5, y + h * 0.8);
    // The hand moves for a long time, which is no waiting.
    for _ in 0..100 {
        x += 0.5;
        stage.window.pointer_move(x, y);
        stage.window.frame(0.1);
        assert!(!stage.shows(SHOWN));
    }
    // Being there does not end it. A move does, and so does a press without one.
    wait(&mut stage, 7.0);
    assert!(stage.shows(SHOWN));
    stage.window.pointer_move(x + 3.0, y);
    stage.window.frame(0.01);
    assert!(!stage.shows(SHOWN));
    wait(&mut stage, 7.0);
    assert!(stage.shows(SHOWN));
    stage.window.pointer_down(x + 3.0, y);
    stage.window.frame(0.01);
    assert!(!stage.shows(SHOWN));
    stage.window.pointer_up(x + 3.0, y);
    wait(&mut stage, 30.0);
    assert!(!stage.shows(SHOWN));
}

#[test]
fn a_second_press_does_nothing_in_the_folder_that_the_first_opened() {
    let mut stage = at(Step::Try);
    let settings = &mut stage.app().settings;
    (settings.single_click, settings.single_click_folders_only) = (true, true);
    stage.rest();
    let camera = stage.at("little/0/0");
    stage.double_click(camera);
    assert!(stage.shows("beach.jpg") && !stage.shows("lake.jpg"));
    assert!(!stage.shows("opens"), "nothing in it is opened");
}

#[test]
fn a_step_comes_from_the_side_one_goes_to_and_a_check_draws_itself() {
    let mut stage = at(Step::Look);
    let left = |stage: &Stage, step: &str| stage.rect(step)[0];
    let rests = left(&stage, "tour/at/1");
    stage.window.click("tour/next");
    stage.window.frame(0.05);
    assert!(left(&stage, "tour/at/2") > rests);
    stage.rest();
    assert!((left(&stage, "tour/at/2") - rests).abs() < 0.01);
    stage.window.click("tour/back");
    stage.window.frame(0.05);
    assert!(left(&stage, "tour/at/1") < rests);
    stage.rest();
    assert!((left(&stage, "tour/at/1") - rests).abs() < 0.01);

    let mut stage = at(Step::Try);
    let moving = |stage: &Stage| {
        let all = stage.window.elements();
        all.iter().filter_map(|el| el.loop_phase).reduce(f64::min)
    };
    stage.window.click("tour/task/3");
    stage.window.frame(0.05);
    let begun = moving(&stage);
    assert!(begun.is_some_and(|phase| phase < 1.0), "{begun:?}");
    for _ in 0..20 {
        stage.window.frame(0.05);
    }
    let drawn = moving(&stage);
    assert!(drawn.is_none_or(|phase| phase >= 1.0), "{drawn:?}");
}

/// Whether the window stays as it is for ten seconds, with nothing under way in it.
fn is_still(stage: &mut Stage) -> bool {
    let seen = |stage: &Stage| -> Vec<_> {
        let all = stage.window.elements();
        let all = all
            .iter()
            .map(|el| format!("{} {:?} {:?}", el.path, el.text, el.rect));
        all.collect()
    };
    let was = seen(stage);
    for _ in 0..100 {
        stage.window.frame(0.1);
    }
    seen(stage) == was && !stage.window.animating()
}

#[test]
fn nothing_moves_by_itself_when_nothing_is_to_move() {
    for is_system in [false, true] {
        let mut stage = Stage::sized((1100.0, 720.0), &["a.txt"]);
        if is_system {
            stage.window.set_system_reduced_motion(true);
        } else {
            stage.app().settings.animations = false;
            stage.app().settings_changed();
        }
        stage.rest();
        stage.run(Command::Welcome);
        for step in Step::ALL {
            assert!(is_still(&mut stage), "{step:?}, the system {is_system}");
            let tour = stage.app().dialog_ref::<Tour>().unwrap();
            assert!(!tour.ink_moves(), "the ink, the system {is_system}");
            if step == Step::Try {
                stage.click("tour/task/3");
                assert!(done(&mut stage)[3]);
                let all = stage.window.elements();
                let mut moving = all.iter().filter(|el| el.loop_phase.is_some());
                assert!(moving.next().is_none(), "the check, the system {is_system}");
            }
            stage.window.click("tour/next");
            stage.window.frame(0.01);
            if step != Step::Ready {
                assert!(!stage.window.animating(), "after {step:?}, {is_system}");
            }
            stage.rest();
        }
    }
}

#[test]
fn what_there_is_more_to_find_shows_its_film_when_it_is_chosen() {
    let mut stage = at(Step::Ready);
    assert!(stage.shows("readme.md"));
    assert_eq!(stage.shows("Open folders in Maia"), can::OPEN_FOLDERS);
    assert!(stage.shows("Search by what files are about"));
    stage.click("tour/more/3");
    assert!(stage.shows("lake.jpg") && !stage.shows("readme.md"));
}

const WINDOWS: [(f32, f32); 6] = [
    (420.0, 320.0),
    (500.0, 400.0),
    (700.0, 500.0),
    (900.0, 560.0),
    (1100.0, 720.0),
    (1920.0, 1080.0),
];
/// Sizes of text, from the least to the most.
const TEXTS: [f32; 5] = [9.0, 12.0, 16.0, 18.0, 24.0];

/// `inner` lies within `outer`, each with its left, top, width and height.
fn holds(outer: [f32; 4], inner: [f32; 4]) -> bool {
    (0..2).all(|at| {
        inner[at] >= outer[at] && inner[at] + inner[at + 2] <= outer[at] + outer[at + 2] + 0.01
    })
}

#[test]
fn every_step_fits_every_window() {
    for (size, text) in WINDOWS
        .into_iter()
        .flat_map(|size| TEXTS.map(|text| (size, text)))
    {
        let mut stage = Stage::sized(size, &["a.txt"]);
        stage.app().settings.font_size = text;
        stage.run(Command::Welcome);
        let mut next = None;
        for step in Step::ALL {
            let at = format!("{step:?} {size:?} text {text}");
            let window = stage.rect("tour");
            let on = stage.rect("tour/next");
            if step == Step::Welcome {
                // What there is of it can be scrolled to in the smallest.
                assert!(on[0] >= 0.0 && on[0] + on[2] <= window[2], "{at}: {on:?}");
            } else {
                assert!(holds(window, on), "{at}: {on:?} in {window:?}");
                assert!(holds(window, stage.rect("tour/back")), "{at}");
                // The way on stays where it is, whatever stands on it.
                let right = [on[0] + on[2], on[1]];
                let was = *next.get_or_insert(right);
                assert!((0..2).all(|to| (was[to] - right[to]).abs() < 0.01), "{at}");
            }
            if step != Step::Ready {
                assert!(holds(window, stage.rect("tour/skip")), "{at}");
            }
            // From here on all four things with their keys are in sight at once.
            let is_usual = size.0 >= 700.0 && text <= 12.0;
            if step == Step::Try && is_usual {
                for task in 0..TASKS.len() {
                    let [_, y, _, h] = stage.rect(&format!("tour/task/{task}"));
                    assert!(y + h <= on[1], "{task} {at}");
                }
            }
            if step == Step::Look && is_usual {
                let [_, y, _, h] = stage.rect("tour/theme/5");
                assert!(y + h <= on[1], "{at}");
            }
            if step == Step::Welcome {
                stage.press("enter");
            } else {
                stage.click("tour/next");
            }
        }
        assert!(!is_open(&mut stage));
    }
}

#[test]
fn what_is_new_can_be_closed_in_every_window() {
    for size in WINDOWS {
        for text in TEXTS {
            let mut stage = Stage::sized(size, &["a.txt"]);
            stage.app().settings.font_size = text;
            stage.run(Command::WhatsNew);
            let (window, done) = (stage.rect("news"), stage.rect("news/done"));
            let at = format!("{size:?} text {text}: {done:?} in {window:?}");
            assert!(holds(window, done), "{at}");
            // There is something of it to read, and nothing of that is under the buttons.
            let [_, y, _, h] = stage.rect("news/scrolls");
            assert!(h >= 48.0 && y + h <= done[1], "{at}: {y} {h}");
            stage.click("news/done");
            assert!(!tells_news(&mut stage));
        }
    }
}

#[test]
fn what_went_wrong_with_folders_is_said_where_they_were_turned_on() {
    if !can::OPEN_FOLDERS {
        return;
    }
    let mut stage = at(Step::Ready);
    let about = "Also when another program";
    assert!(stage.shows(about));
    // Nothing can be given to a program that is not known.
    stage.app().engines.around.program = None;
    stage.window.update(|app, _| app.open_folders_here(true));
    stage.comes_to("the answer", |stage| stage.app().setup.is_ready());
    let all = stage.window.elements();
    let said = "Couldn't change the default file manager";
    let is_in_tour = |el: &&rune::ElementInfo| {
        el.path.contains("tour/at/4") || el.path.contains("tour%2Fat%2F4")
    };
    let mut here = all
        .iter()
        .filter(is_in_tour)
        .filter_map(|el| el.text.as_ref());
    assert!(here.any(|it| it.contains(said)));
    assert!(!stage.shows(about));
}

#[test]
fn a_folder_that_is_found_stands_with_its_way_as_the_system_writes_it() {
    let mut stage = at(Step::Try);
    stage.press("ctrl p");
    stage.write("holi");
    let way = format!("~{}Pictures", std::path::MAIN_SEPARATOR);
    assert!(stage.shows(&way));
}

#[test]
fn the_tour_begins_with_the_themes_that_belong_to_the_look() {
    let themes = |mut stage: Stage| {
        stage.run(Command::Welcome);
        stage.press("enter");
        let shown = stage.labels("radio");
        press(&mut stage, "radio", &shown[1]);
        (shown, stage.app().settings.theme.clone())
    };
    let (own, _) = themes(Stage::new(&["a.txt"]));
    assert_eq!(own[..2], ["Day", "Night"]);
    let styled = super::command_bar::styled((1000.0, 700.0), &["a.txt"]);
    let (windows, taken) = themes(styled);
    assert_eq!(windows[..2], ["Windows Light", "Windows Dark"]);
    assert_eq!(taken, maia_theme::OF_WINDOWS.1);
}

/// A window of somebody who had `seen` this version, as it is started.
fn started(seen: &str) -> Stage {
    let mut stage = Stage::new(&["a.txt"]);
    // What was kept says that Maia was here.
    stage.window.update(|app, _| app.greet());
    stage.rest();
    stage.press("escape");
    stage.app().finish();
    let app = stage.app();
    app.notices = crate::notice::Notices::default();
    app.setup.said_updated = false;
    app.saved.seen_version = seen.into();
    stage.window.update(|app, _| app.greet());
    stage.rest();
    stage
}

const UPDATED: &str = "Maia is updated to";

#[test]
fn a_first_window_on_the_drives_tells_of_an_update_and_shows_the_tour_too() {
    let mut stage = Stage::with((1100.0, 720.0), &["a.txt"], |around, _| {
        let mut first = App::open(around.clone(), &[]);
        first.settings.startup = Startup::Computer;
        first.keep_settings();
        first.saved.seen_version = "0.8.5".into();
        first.keep_saved();
        first.finish();
        App::open(around, &[])
    });
    stage.window.update(|app, _| app.greet());
    stage.rest();
    let at = stage.app().tab().path.clone();
    assert_eq!(at, Path::new(crate::place::COMPUTER));
    assert!(stage.shows(UPDATED) && !tells_news(&mut stage));
    press(&mut stage, "button", "What’s New");
    assert!(tells_news(&mut stage));
    stage.click("news/tour");
    press(&mut stage, "tab", "Try it");
    stage.press("space");
    assert!(done(&mut stage)[3]);
    stage.press("escape");
    assert!(!is_open(&mut stage));
    assert_eq!(stage.app().tab().path, at);
}

#[test]
fn the_first_start_shows_the_tour_and_says_how_to_find_it_again() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.window.update(|app, _| app.greet());
    stage.rest();
    assert!(stage.shows("Welcome to Maia") && !stage.shows(UPDATED));
    assert_eq!(stage.app().saved.seen_version, VERSION);
    stage.press("escape");
    assert!(stage.shows("“Welcome Tour” in the command palette shows it again"));
}

#[test]
fn an_update_is_told_of_once_and_leads_to_what_is_new() {
    let mut stage = started("0.8.5");
    assert!(!is_open(&mut stage) && !tells_news(&mut stage));
    let said = |stage: &mut Stage| {
        let all = stage.app().notices.all().iter();
        all.filter(|notice| notice.words.contains(UPDATED)).count()
    };
    assert_eq!(said(&mut stage), 1);
    // The one that put it in place tells of it as well.
    stage.window.update(|app, _| app.say_updated(VERSION));
    stage.rest();
    assert_eq!(said(&mut stage), 1);
    press(&mut stage, "button", "What’s New");
    assert!(tells_news(&mut stage));
    stage.press("escape");
    assert_eq!(said(&mut stage), 0);
    stage.window.update(|app, _| {
        app.say_updated(VERSION);
        app.greet();
    });
    stage.rest();
    assert_eq!(said(&mut stage), 0);

    let mut stage = started(VERSION);
    assert_eq!(said(&mut stage), 0);
}

#[test]
fn a_start_like_any_other_opens_and_says_nothing() {
    let mut stage = started(VERSION);
    assert!(!is_open(&mut stage) && !tells_news(&mut stage));
    assert_eq!(stage.app().notices.all(), []);
    assert_eq!(stage.app().saved.seen_version, VERSION);
}

#[test]
fn who_comes_from_far_back_sees_the_page_and_no_notice() {
    let mut stage = started("0.7.3");
    assert!(tells_news(&mut stage));
    stage.window.update(|app, _| app.say_updated(VERSION));
    stage.press("escape");
    assert!(!stage.shows(UPDATED));
}

#[test]
fn what_else_is_said_on_a_start_waits_until_the_page_is_closed() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::WhatsNew);
    stage.app().notices.say("Something else");
    for _ in 0..600 {
        stage.window.frame(0.1);
    }
    stage.press("escape");
    assert!(stage.shows("Something else"));
}

#[test]
fn older_versions_are_a_press_away_on_the_same_page() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::WhatsNew);
    for it in &VERSIONS {
        let label = format!("Version {}, {}", it.number, it.date);
        press(&mut stage, "tab", &label);
        assert!(stage.shows(&format!("Maia {}", it.number)) && stage.shows(it.words));
    }
    stage.click("news/done");
    assert!(!tells_news(&mut stage));
    assert!(!stage.shows("command palette"));
}

#[test]
fn what_is_new_leads_to_the_tour_the_keys_and_the_option_it_speaks_of() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::WhatsNew);
    let option = "Look for updates every day";
    press(
        &mut stage,
        "button",
        "Open Options: Maia says when there is a newer one",
    );
    assert!(stage.shows(option));
    while !tells_news(&mut stage) || stage.app().dialog_as::<WhatsNew>().is_none() {
        stage.press("escape");
    }
    stage.click("news/keys");
    assert!(stage.app().dialog_as::<WhatsNew>().is_none());
    while stage.app().dialog_as::<WhatsNew>().is_none() {
        stage.press("escape");
    }
    stage.click("news/tour");
    assert!(is_open(&mut stage));
}

#[test]
fn about_says_which_version_this_is() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::About);
    assert!(stage.shows(&format!("Version {VERSION}")));
    press(&mut stage, "button", "What’s New");
    assert!(tells_news(&mut stage));
}
