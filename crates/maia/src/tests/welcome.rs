//! The tour, what is new, and what Maia is.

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
    assert!(stage.shows("It is in the command palette: Welcome Tour"));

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
fn what_is_new_can_be_asked_for() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::WhatsNew);
    assert!(stage.shows("Maia, made anew"));
    stage.press("escape");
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
