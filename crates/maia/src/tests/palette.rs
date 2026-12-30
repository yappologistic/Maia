//! The palette and the keys of commands.

use maia_config::Command;

use super::Stage;
use crate::finder::Finder;
use crate::options::keys::KeyEditor;

fn options(stage: &Stage) -> Vec<String> {
    stage.labels("option")
}

#[test]
fn a_command_is_found_by_its_name_and_run_by_return() {
    let mut stage = Stage::new(&["letter.txt"]);
    stage.press("ctrl shift p");
    assert!(stage.shows("Navigate"), "with nothing typed all are listed");
    stage.write("new fold");
    assert_eq!(options(&stage).first().unwrap(), "New Folder");
    stage.press("enter");
    assert!(stage.is("New folder"));
    assert_eq!(stage.app().saved.recent_cmds, ["new_folder"]);
    stage.press("escape");
    stage.press("ctrl shift p");
    assert_eq!(options(&stage).first().unwrap(), "New Folder");
    assert!(stage.shows("Recent"));
    stage.press("escape");
    assert!(stage.app().over.dialog.is_none());
}

#[test]
fn what_is_not_possible_stays_in_the_palette() {
    let mut stage = Stage::new(&["letter.txt"]);
    stage.press("ctrl shift p");
    stage.write("close left tabs");
    stage.press("enter");
    assert!(stage.app().over.dialog.is_some());
    assert!(stage.shows("Not possible here."));
}

#[test]
fn tab_goes_through_the_categories_that_have_something() {
    let mut stage = Stage::new(&[]);
    stage.press("ctrl shift p");
    stage.write("inspector");
    stage.press("shift tab");
    let all = options(&stage);
    assert!(!all.is_empty() && all.len() < 30);
    stage.press("tab");
    assert!(options(&stage).len() > all.len(), "from the last to all");
}

#[test]
fn options_are_found_by_the_keys_that_are_set_there() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Palette);
    stage.write("shortcuts");
    assert_eq!(options(&stage), ["Options"]);
}

#[test]
fn commands_get_stars() {
    let mut stage = Stage::new(&[]);
    stage.app().saved.quick.clear();
    stage.press("ctrl shift p");
    stage.write("refresh");
    stage.press("ctrl d");
    assert_eq!(stage.app().saved.quick, ["refresh"]);
    let star = stage.called("button", "Take the Star");
    stage.click(&star);
    assert_eq!(stage.app().saved.quick, [""; 0]);
}

#[test]
fn an_alias_finds_its_command_first_and_belongs_to_one() {
    let mut stage = Stage::new(&[]);
    stage.press("ctrl shift p");
    stage.write("refresh");
    stage.press("f2");
    stage.write("zap");
    stage.press("enter");
    assert_eq!(stage.app().saved.aliases.get("refresh").unwrap(), "zap");
    assert!(
        stage
            .app()
            .dialog_as::<Finder<super::super::palette::Commands>>()
            .is_some()
    );
    stage.press("escape");
    stage.press("ctrl shift p");
    stage.write("zap");
    assert_eq!(options(&stage), ["Refresh"]);
    stage.window.update(|app, _| {
        let editor = KeyEditor::naming(app, Command::Undo);
        app.show(editor);
    });
    stage.rest();
    stage.write("ZAP");
    stage.press("enter");
    assert!(stage.shows("already finds “Refresh”"));
    assert_eq!(stage.app().saved.aliases.get("undo"), None);
}

#[test]
fn keys_are_heard_and_taken_over() {
    let mut stage = Stage::new(&["letter.txt"]);
    let keys = |stage: &mut Stage| {
        let bindings = stage.app().keymap.bindings(Command::ToggleHidden).to_vec();
        let written = bindings.iter().map(|it| maia_config::keys::write(it));
        written.collect::<Vec<_>>()
    };
    let before = keys(&mut stage);
    stage.press("ctrl shift p");
    stage.write("toggle hidden");
    stage.press("ctrl enter");
    assert!(stage.shows("Press the new keys"));
    // Keys that do something else at any other time.
    stage.press("ctrl k");
    stage.press("tab");
    stage.press("backspace");
    stage.press("ctrl k");
    stage.press("ctrl h");
    stage.press("enter");
    let new = ["Ctrl+K, Ctrl+H".to_owned()];
    assert_eq!(keys(&mut stage), [&before[..], &new].concat());
    let hidden = stage.app().settings.show_hidden;
    stage.press("escape");
    stage.press("escape");
    stage.strike("ctrl k");
    stage.press("ctrl h");
    assert_ne!(stage.app().settings.show_hidden, hidden);

    // Keys of another command are asked about.
    stage.window.update(|app, _| {
        let editor = KeyEditor::hearing(app, Command::ToggleHidden);
        app.show(editor);
    });
    stage.press("f2");
    stage.press("enter");
    assert!(stage.shows("F2 already runs “Rename”."));
    // Only one of the two would run, so nobody is told that both can have them.
    assert!(!stage.shows("Use for Both"));
    let here = stage.called("button", "Use Them Here Instead");
    stage.click(&here);
    let more = [new[0].clone(), "F2".to_owned()];
    assert_eq!(keys(&mut stage), [&before[..], &more].concat());
    assert_eq!(stage.app().keymap.first(Command::Rename), None);

    let gone = stage.called("button", &format!("Remove {}", before[0]));
    stage.click(&gone);
    assert_eq!(keys(&mut stage), more);
    let reset = stage.called("button", "Reset Keys");
    stage.click(&reset);
    assert_eq!(keys(&mut stage), before);
}

#[test]
fn keys_are_taken_after_a_pause_too() {
    let mut stage = Stage::new(&[]);
    stage.window.update(|app, _| {
        let editor = KeyEditor::hearing(app, Command::About);
        app.show(editor);
    });
    stage.press("alt q");
    for _ in 0..90 {
        stage.window.frame(super::FRAME);
    }
    let bindings = stage.app().keymap.bindings(Command::About).to_vec();
    assert_eq!(maia_config::keys::write(&bindings[0]), "Alt+Q");
}

#[test]
fn the_buttons_of_the_mouse_run_commands() {
    let mut stage = Stage::new(&["sub/"]);
    let (home, sub) = (stage.path(""), stage.path("sub"));
    let id = stage.app().panels.active();
    stage
        .window
        .update(move |app, _| app.go(id, crate::tab::Moment::new(sub)));
    stage.rest();
    stage.window.update(|app, tx| {
        crate::input::button(app, rune::PointerButton::Back, tx);
    });
    stage.rest();
    assert_eq!(stage.app().tab().path, home);
}

#[test]
fn a_category_says_when_what_is_typed_is_in_others() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.run(Command::Palette);
    stage.click("palette/shelf/Tabs");
    stage.write("rename");
    assert!(stage.shows("Only commands of other categories match"));
    stage.write("xyz");
    assert!(stage.shows("No command matches"));
}

#[test]
fn the_start_of_several_keys_stands_at_the_foot_until_the_next() {
    let mut stage = Stage::new(&["a.txt"]);
    stage.app().settings.hotkeys = [("properties".to_owned(), vec!["G, P".to_owned()])].into();
    stage.app().keep_settings();
    stage.rest();
    stage.strike("g");
    stage.window.frame(super::FRAME);
    assert!(stage.shows("and then?"));
    for _ in 0..120 {
        stage.window.frame(super::FRAME);
    }
    stage.rest();
    assert!(!stage.shows("and then?"), "nobody waits for ever");
}
