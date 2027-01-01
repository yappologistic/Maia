//! Return and Command with the arrows in the style of macOS: a name is given in the list, by one
//! Return at a time, and everywhere else Return still opens.

use std::path::PathBuf;

use maia_base::can;
use maia_config::Command;
use maia_config::keys::CONTROL_APART;
use maia_desktop::appearance::Scheme;
use maia_desktop::portal::{Mode, Pick};

use super::{Stage, styled};
use crate::app::App;
use crate::list::Mode as Shown;
use crate::place;
use crate::scenes::made_up;
use crate::scenes::manner::put_on_mac;
use crate::tab::Moment;

const FILES: [&str; 4] = ["a/x/deep.txt", "a/y.txt", "b/z.txt", "c.txt"];

#[test]
fn return_gives_a_name_and_command_down_opens() {
    let mut stage = styled((900.0, 560.0), &FILES);
    stage.run(Command::ViewTree);
    stage.click(&stage.item("a"));
    stage.press("enter");
    let mut writes = false;
    stage.window.update(|_, tx| writes = tx.text_focused());
    assert!(writes, "its name is being written");
    stage.press("escape");
    let before = stage.app().tab().path.clone();
    stage.press("ctrl down");
    assert_eq!(stage.app().tab().path, before.join("a"));
    // That is Command and the arrow up where there is a Command key.
    stage.press(if CONTROL_APART { "ctrl up" } else { "alt up" });
    assert_eq!(stage.app().tab().path, before);
    // The keyboard goes on alone by Option and Shift, which leaves the choice as it is.
    stage.sees("c.txt");
    stage.click(&stage.item("b"));
    assert_eq!(stage.chosen(), ["b"]);
    stage.press("alt shift down");
    assert_eq!(stage.chosen(), ["b"]);
    let tab = stage.app().tab();
    assert_ne!(tab.choice.cursor, tab.choice.marks.iter().next());
    // Without the style it is as it was.
    stage.app().settings.mac_style = false;
    stage.app().settings_changed();
    stage.rest();
    stage.click(&stage.item("b"));
    stage.press("enter");
    assert_eq!(stage.app().tab().path, before.join("b"));
}

/// Presses Return in the field of the filter, with `text` typed there.
fn filter_and_return(stage: &mut Stage, text: &str) {
    stage.run(Command::FocusFilter);
    stage.write(text);
    stage.rest();
    stage.press("enter");
}

#[test]
fn return_opens_what_a_filter_found_and_gives_it_no_name() {
    let mut stage = styled((900.0, 560.0), &["work/a.txt", "other/b.txt"]);
    let before = stage.app().tab().path.clone();
    filter_and_return(&mut stage, "wor");
    assert!(stage.app().underway.rename.is_none());
    assert_eq!(stage.app().tab().path, before.join("work"));
}

#[test]
fn return_opens_the_one_that_the_arrows_went_to_from_the_filter() {
    let mut stage = styled((900.0, 560.0), &["work 1/a.txt", "work 2/b.txt"]);
    let before = stage.app().tab().path.clone();
    stage.run(Command::FocusFilter);
    stage.write("work");
    stage.rest();
    stage.press("down");
    stage.press("down");
    let at = stage.app().tab().choice.cursor;
    assert!(at.is_some(), "the arrows choose in the list");
    stage.press("enter");
    assert!(stage.app().underway.rename.is_none());
    assert_eq!(stage.app().tab().path, before.join("work 2"));
}

#[test]
fn return_does_nothing_to_several_files_however_often_it_is_pressed() {
    let mut stage = styled((900.0, 560.0), &["a.txt", "b.txt", "c.txt"]);
    stage.run(Command::SelectAll);
    for _ in 0..3 {
        stage.press("enter");
        assert!(stage.app().over.dialog.is_none());
        assert!(stage.app().underway.rename.is_none());
    }
    assert_eq!(stage.names(), ["a.txt", "b.txt", "c.txt"]);
    assert!(stage.shows("Choose one item to give it a name with Return"));
    // The command by its own key and in the menu is for several as before.
    stage.press("f2");
    assert!(stage.app().over.dialog.is_some());
}

#[test]
fn return_held_down_or_pressed_twice_changes_and_opens_nothing() {
    for name in ["work", "a.txt"] {
        let mut stage = styled((900.0, 560.0), &["work/in.txt", "a.txt"]);
        let before = stage.app().tab().path.clone();
        let same = |stage: &mut Stage| {
            assert_eq!(stage.app().tab().path, before);
            assert_eq!(stage.names(), ["a.txt", "work"]);
            assert!(stage.app().over.dialog.is_none());
            assert!(stage.is("work/in.txt") && stage.is("a.txt"));
        };
        stage.click(&stage.item(name));
        stage.keep_down("enter", 40);
        same(&mut stage);
        assert!(
            stage.app().underway.rename.is_some(),
            "it is still being named"
        );
        stage.press("escape");
        stage.strike("enter");
        stage.strike("enter");
        stage.rest();
        same(&mut stage);
        // The Return that ends a name, held on, does not begin the next one.
        stage.press("escape");
        stage.click(&stage.item(name));
        stage.press("enter");
        stage.keep_down("enter", 40);
        same(&mut stage);
        assert!(stage.app().underway.rename.is_none());
    }
}

#[test]
fn return_opens_what_cannot_get_a_name_and_answers_who_asked_for_a_file() {
    // In the trash nothing gets a name, and nothing leaves it. On a Mac the Finder shows it.
    if can::TRASH {
        let mut stage = styled((900.0, 560.0), &["a.txt", "b.txt"]);
        stage.click(&stage.item("a.txt"));
        stage.run(Command::Trash);
        stage.comes_to("it is in the trash", |stage| stage.trashed() == 1);
        let (id, bin) = (
            stage.app().panels.active(),
            stage.app().engines.around.bin.front(),
        );
        stage.app().go(id, Moment::new(bin));
        stage.comes_to("it is listed", |stage| stage.names() == ["a.txt"]);
        stage.click(&stage.item("a.txt"));
        stage.press("enter");
        stage.press("enter");
        assert!(stage.app().underway.rename.is_none());
        assert_eq!(stage.trashed(), 1);
        assert!(stage.is("b.txt") && !stage.is("a.txt"));
    }

    // Another program asked for a file: Return hands over the one that is chosen.
    let asked = Pick {
        mode: Mode::Open,
        ..Pick::default()
    };
    let mut stage = Stage::with((980.0, 640.0), &["a.txt", "b.txt"], |around, _| {
        App::to_pick(around, asked, None)
    });
    put_on_mac(stage.app(), Scheme::Light, false);
    stage.rest();
    stage.click(&stage.item("b.txt"));
    stage.press("enter");
    assert!(stage.app().underway.rename.is_none());
    let picking = stage.window.state.picking.as_ref();
    let (answer, _) = picking.unwrap().answer().expect("it is handed over");
    let path = maia_base::uri::to_path(&answer.addresses[0]).unwrap();
    assert!(path.ends_with("b.txt"));
}

#[test]
fn return_opens_a_drive_and_a_folder_within_an_archive_that_a_filter_found() {
    let mut stage = styled((900.0, 560.0), &["in/deep/top.txt"]);
    if stage.lend(&["bsdtar", "7z"]) {
        let (inside, zip) = (stage.path("in"), stage.path("old.zip"));
        let task = maia_ops::Task::Compress {
            sources: vec![inside],
            to: zip.clone(),
            level: maia_ops::archive::Level::Fast,
            password: None,
        };
        stage.window.update(|app, _| app.start(task, None));
        stage.comes_to("it is made", |stage| stage.is("old.zip"));
        let id = stage.app().panels.active();
        stage.app().go(id, Moment::new(zip));
        stage.comes_to("it is read", |stage| stage.names() == ["in"]);
        filter_and_return(&mut stage, "in");
        stage.comes_to("it is open", |stage| stage.names() == ["deep"]);
        assert!(stage.app().underway.rename.is_none());
    }

    let mut stage = Stage::with((900.0, 560.0), &["note.txt"], |around, home| {
        let kernel = around.kernel.mounts.parent().unwrap().to_owned();
        made_up::drives(&kernel, &home.with_file_name("tools")).unwrap();
        let app = App::open(around, &[place::COMPUTER.into(), home]);
        made_up::rooms(&app.engines.rooms);
        app
    });
    put_on_mac(stage.app(), Scheme::Light, false);
    stage.run(Command::Computer);
    stage.click(&stage.item("System"));
    stage.press("enter");
    assert!(stage.app().underway.rename.is_none());
    assert_eq!(stage.app().tab().path, PathBuf::from("/"));
}

#[test]
fn every_place_that_names_the_key_that_opens_names_the_true_one() {
    let mut stage = styled((1100.0, 760.0), &FILES);
    let opens = maia_ui::chord("Ctrl+Down");
    let says = format!("{opens} always opens what the keyboard is at");
    let keys = |stage: &mut Stage, command| crate::keys::caps(&stage.app().keymap, command);
    assert_eq!(keys(&mut stage, Command::Activate), ["Ctrl", "Down"]);
    assert_eq!(keys(&mut stage, Command::Rename), ["Enter"]);
    stage.run(Command::Welcome);
    let mut steps = 0;
    while !stage.shows(&says) {
        assert!(!stage.shows("Enter always opens what the keyboard is at"));
        steps += 1;
        assert!(steps < 20, "no step says it: {:?}", stage.labels("heading"));
        stage.window.click("tour/next");
        stage.rest();
    }
}

#[test]
fn command_and_a_number_choose_the_view() {
    let mut stage = styled((900.0, 560.0), &FILES);
    let mode = |stage: &mut Stage, keys: &str| {
        stage.press(keys);
        stage.rest();
        stage.app().tab().mode()
    };
    assert!(matches!(mode(&mut stage, "ctrl 1"), Shown::Tiles(_)));
    for (keys, shown) in [
        ("ctrl 3", Shown::Columns),
        ("ctrl 4", Shown::Stack),
        ("ctrl 2", Shown::Tree),
    ] {
        // A second time changes nothing.
        let seen = [mode(&mut stage, keys), mode(&mut stage, keys)];
        assert_eq!(seen, [shown; 2]);
    }
    // Without the style they are for the tabs.
    stage.app().settings.mac_style = false;
    stage.app().settings_changed();
    stage.rest();
    assert_eq!(mode(&mut stage, "ctrl 3"), Shown::Tree);
}
