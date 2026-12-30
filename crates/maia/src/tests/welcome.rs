//! The tour, what is new, and what Maia is.

use std::path::Path;

use maia_base::can;
use maia_config::Command;

use super::Stage;
use crate::start::VERSION;
use crate::welcome::Welcome;

fn is_open(stage: &mut Stage) -> bool {
    stage.app().dialog_ref::<Welcome>().is_some()
}

fn press(stage: &mut Stage, role: &str, label: &str) {
    let path = stage.called(role, label);
    stage.click(&path);
}

#[test]
fn the_tour_is_walked_by_keys_and_sets_what_is_chosen() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Welcome);
    assert!(stage.shows("Welcome to Maia"));
    stage.press("enter");
    press(&mut stage, "radio", "Graphite");
    assert_eq!(stage.app().settings.theme, "Graphite");
    press(&mut stage, "button", "Continue");
    press(&mut stage, "radio", "Roomy");
    assert!((stage.app().settings.spacing - 1.25).abs() < 0.001);
    press(&mut stage, "button", "Continue");
    press(&mut stage, "radio", "One click. Opens at once");
    press(&mut stage, "switch", "Only folders");
    assert!(stage.app().settings.single_click && stage.app().settings.single_click_folders_only);
    press(&mut stage, "button", "Continue");
    press(&mut stage, "radio", "Show them");
    assert!(stage.app().settings.show_hidden);
    stage.click("tour/back");
    assert!(stage.shows("Opening things"));
    // Right goes on to the last page, and past it the window is there.
    for _ in 0..8 {
        assert!(is_open(&mut stage));
        stage.press("right");
    }
    assert!(!is_open(&mut stage));
}

#[test]
fn the_first_start_shows_the_tour_and_an_update_what_is_new() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.window.update(|app, _| app.greet());
    stage.rest();
    assert!(stage.shows("Welcome to Maia"));
    assert_eq!(stage.app().saved.seen_version, VERSION);
    stage.press("escape");
    assert!(stage.shows("“Welcome Tour” in the command palette shows it again"));

    // The next start: what it kept says that it was here, and has seen this version.
    let app = stage.app();
    app.finish();
    stage.window.update(|app, _| app.greet());
    stage.rest();
    assert!(!is_open(&mut stage));

    stage.app().saved.seen_version = "0.7.3".into();
    stage.window.update(|app, _| app.greet());
    stage.rest();
    assert!(is_open(&mut stage) && stage.shows("Maia, made anew"));
}

#[test]
fn the_page_of_extras_speaks_of_as_many_as_there_are() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Welcome);
    for _ in 0..5 {
        stage.press("right");
    }
    assert!(stage.shows("Search by what files are about"));
    assert_eq!(stage.shows("Open folders in Maia"), can::OPEN_FOLDERS);
    assert_eq!(stage.shows("Two extras"), can::OPEN_FOLDERS);
}

#[test]
fn a_theme_is_seen_in_the_whole_window_while_the_hand_is_at_it() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Welcome);
    stage.press("right");
    let (own, night) = (stage.app().look.colors, maia_theme::by_id("Night").colors());
    assert_ne!(own, night);
    let card = stage.called("radio", "Night");
    stage.hover(&card, 0.1);
    assert_eq!(stage.app().look.colors, night);
    // Looking is not choosing, also when one goes on from there.
    stage.press("right");
    assert!(stage.shows("A comfortable size"));
    assert_eq!(stage.app().look.colors, own);
    assert_ne!(stage.app().settings.theme, "Night");
}

#[test]
fn a_film_plays_a_few_times_and_then_rests_on_what_it_is_about() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Welcome);
    for _ in 0..6 {
        stage.press("right");
    }
    assert!(stage.shows("shopping.md") && !stage.shows("Holiday photos"));
    let mut arrived = 0;
    let mut was = false;
    for _ in 0..600 {
        stage.window.frame(0.1);
        let is = stage.shows("sunset.jpg");
        arrived += usize::from(is && !was);
        was = is;
    }
    assert_eq!(arrived, 4);
    // As this system writes it.
    let found = Path::new("~").join("Pictures").display().to_string();
    assert!(stage.shows(&found), "it rests with the folder found");
    stage.app().settings.animations = false;
    stage.app().settings_changed();
    stage.press("left");
    stage.press("right");
    assert!(stage.shows(&found), "nothing moves, so it is there at once");
}

#[test]
fn every_page_has_what_it_shows_in_sight_or_can_be_scrolled_to() {
    for size in [(420.0, 320.0), (700.0, 500.0), (1920.0, 1080.0)] {
        let mut stage = Stage::sized(size, &["a.txt"]);
        stage.run(Command::Welcome);
        for _ in 0..11 {
            let next = stage.at("tour/next");
            assert!(next.0 < size.0 && next.1 < size.1);
            stage.click("tour/next");
        }
        assert!(!is_open(&mut stage));
    }
}

#[test]
fn the_buttons_of_the_tour_fit_beside_the_pictures_on_a_small_screen() {
    let mut stage = Stage::sized((900.0, 560.0), &["a.txt"]);
    stage.run(Command::Welcome);
    for _ in 0..11 {
        let [x, _, wide, _] = stage.rect("tour/next");
        assert!(x + wide <= stage.rect("tour/scrolls")[0], "{x} {wide}");
        stage.click("tour/next");
    }
    assert!(!is_open(&mut stage));
}

#[test]
fn what_is_new_can_be_asked_for() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::WhatsNew);
    assert!(stage.shows("Maia, made anew") && stage.shows(&format!("Version {VERSION}")));
    press(&mut stage, "button", "Skip");
    assert!(!is_open(&mut stage) && !stage.shows("command palette"));
}

#[test]
fn about_says_which_version_this_is() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::About);
    assert!(stage.shows(&format!("Version {VERSION}")));
    press(&mut stage, "button", "What’s New");
    assert!(is_open(&mut stage));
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
