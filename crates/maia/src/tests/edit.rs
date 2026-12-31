//! Changing a small text in the panel beside a list.

use std::sync::mpsc::Sender;
use std::time::Duration;

use maia_config::Command;
use rune::QuitResponse;

use super::{Stage, slow_disk};
use crate::quit::Quits;

/// A window where the text of `notes.txt` is being changed.
fn editing() -> Stage {
    let mut stage = Stage::new(&["notes.txt", "folder/"]);
    std::fs::write(stage.path("notes.txt"), "one lamp\ntwo lamps\n").unwrap();
    stage.run(Command::Refresh);
    stage.choose("notes.txt");
    stage.press("shift f4");
    assert!(stage.app().panels.now().inspector, "the panel opens");
    stage
}

fn text(stage: &mut Stage) -> String {
    let id = stage.app().panels.active();
    let edited = stage.app().edited(id).map(|edit| edit.text.clone());
    edited.unwrap_or_default()
}

fn on_disk(stage: &Stage) -> String {
    std::fs::read_to_string(stage.path("notes.txt")).unwrap()
}

#[test]
fn a_text_can_be_edited_while_the_preview_is_closed() {
    let mut stage = Stage::new(&["notes.txt", "folder/"]);
    assert!(!stage.app().panels.now().inspector);
    stage.choose("folder");
    assert!(!stage.app().can(Command::EditInPreview));
    stage.choose("notes.txt");
    assert!(stage.app().can(Command::EditInPreview));
}

#[test]
fn what_is_typed_is_saved_and_undone() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("No ");
    assert_eq!(text(&mut stage), "No one lamp\ntwo lamps\n");
    assert!(stage.shows("Not saved"));
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    stage.press("ctrl s");
    assert_eq!(on_disk(&stage), "No one lamp\ntwo lamps\n");
    assert!(stage.shows("Saved notes.txt") && !stage.shows("Not saved"));
    stage.press("escape");
    assert!(text(&mut stage).is_empty(), "it is over");
    assert_eq!(stage.chosen(), ["notes.txt"]);
    assert!(stage.shows("No one lamp"), "the preview has the new text");
    stage.run(Command::Undo);
    stage.wait_until(|stage| on_disk(stage) == "one lamp\ntwo lamps\n");
}

/// Not every system can put a new file in the place of an old one in one step, and a list that is
/// read between the two does not have it.
#[test]
fn a_file_that_was_away_while_it_was_saved_is_still_chosen() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("No ");
    std::fs::rename(stage.path("notes.txt"), stage.path("aside")).unwrap();
    stage.run(Command::Refresh);
    assert_eq!(stage.names(), ["folder", "aside"]);
    std::fs::rename(stage.path("aside"), stage.path("notes.txt")).unwrap();
    stage.press("ctrl s");
    stage.run(Command::Refresh);
    stage.press("escape");
    assert_eq!(stage.chosen(), ["notes.txt"]);
    assert!(stage.shows("No one lamp"), "the preview has the new text");
}

/// Or else the next Delete would be about it.
#[test]
fn a_text_that_was_let_go_of_is_not_chosen_again_when_it_is_saved() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("No ");
    stage.app().tab_mut().choice.clear();
    stage.press("ctrl s");
    assert_eq!(on_disk(&stage), "No one lamp\ntwo lamps\n");
    stage.run(Command::Refresh);
    assert_eq!(stage.chosen(), Vec::<String>::new());
}

/// The disk takes its time, and whoever asked for the editor types on.
#[test]
fn what_is_typed_before_the_editor_is_there_is_for_it() {
    let mut stage = Stage::new(&["notes.txt", "other.txt"]);
    std::fs::write(stage.path("notes.txt"), "one lamp\ntwo lamps\n").unwrap();
    stage.run(Command::Refresh);
    stage.choose("notes.txt");
    for keys in ["shift f4", "ctrl home", "delete", "delete"] {
        stage.strike(keys);
    }
    stage.write("O");
    assert_eq!(text(&mut stage), "Oe lamp\ntwo lamps\n");
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    assert_eq!(stage.app().tab().filter.text, "");
    assert_eq!(stage.names(), ["notes.txt", "other.txt"]);
}

#[test]
fn escape_gives_up_an_editor_that_does_not_come() {
    let mut stage = Stage::new(&["notes.txt", "other.txt"]);
    stage.choose("notes.txt");
    stage.strike("shift f4");
    stage.strike("escape");
    stage.press("down");
    assert_eq!(text(&mut stage), "");
    assert_eq!(stage.chosen(), ["other.txt"], "the list has the keys");
}

/// Whatever comes between, the keyboard is not lost to an editor that never gets it.
#[test]
fn a_question_ends_the_wait_for_an_editor() {
    let mut stage = Stage::new(&["notes.txt", "other.txt"]);
    stage.choose("notes.txt");
    stage.strike("shift f4");
    stage.run(Command::Options);
    stage.press("escape");
    let is_holding = stage.app().is_holding_keys();
    assert!(!is_holding);
}

#[test]
fn keys_of_the_window_do_not_reach_the_list_while_one_types() {
    let mut stage = editing();
    stage.press("ctrl a");
    stage.press("delete");
    assert_eq!(text(&mut stage), "");
    assert!(stage.is("notes.txt"));
    stage.write("a b");
    assert_eq!(text(&mut stage), "a b");
}

#[test]
fn a_change_that_is_not_saved_is_asked_about() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    stage.press("escape");
    assert!(stage.shows("Save the changes to “notes.txt”?"));
    stage.click("edit/back");
    assert_eq!(text(&mut stage), "xone lamp\ntwo lamps\n");
    // The panel closes, the change is still there.
    stage.run(Command::ToggleInspector);
    assert!(stage.shows("Save the changes to “notes.txt”?"));
    stage.click("edit/back");
    assert!(stage.app().panels.now().inspector);
    assert_eq!(text(&mut stage), "xone lamp\ntwo lamps\n");
    stage.run(Command::ToggleInspector);
    stage.click("edit/yes");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert!(stage.app().over.dialog.is_none());
    // Where a file is written in two steps, the list may be without it for a moment.
    stage.wait_until(|stage| stage.chosen() == ["notes.txt"]);
    stage.press("shift f4");
    stage.press("ctrl home");
    stage.write("y");
    stage.press("escape");
    stage.click("edit/no");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert_eq!(text(&mut stage), "");
}

/// Some systems write a file in two steps, and a list that is read between them does not have it.
#[test]
fn a_file_that_is_saved_stays_chosen_though_a_list_did_not_have_it() {
    for is_open in [true, false] {
        let mut stage = editing();
        stage.press("ctrl home");
        stage.write("x");
        if is_open {
            stage.press("escape");
        } else {
            stage.run(Command::ToggleInspector);
        }
        let (file, aside) = (stage.path("notes.txt"), stage.path(".aside"));
        std::fs::rename(&file, &aside).unwrap();
        stage.run(Command::Refresh);
        std::fs::rename(&aside, &file).unwrap();
        stage.run(Command::Refresh);
        assert_eq!(stage.chosen(), [""; 0]);
        stage.click("edit/yes");
        assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
        assert_eq!(stage.app().panels.now().inspector, is_open);
        assert_eq!(
            stage.chosen(),
            ["notes.txt"],
            "with the preview open: {is_open}"
        );
    }
}

/// What the person let go of is not to be chosen again by a save, or the next command would be about
/// it: [`Command::Trash`], for one.
#[test]
fn a_file_that_was_let_go_of_is_not_chosen_when_it_is_saved() {
    type Way = fn(&mut Stage);
    let ways: [(&str, Way); 4] = [
        ("elsewhere and back", |stage| {
            stage.go("folder");
            stage.run(Command::Back);
            stage.run(Command::SelectNone);
        }),
        ("a band over nothing", |stage| {
            let [x, y, ..] = stage.rect(&stage.item("notes.txt"));
            stage.carry((x + 40.0, y + 250.0), (x + 120.0, y + 330.0));
        }),
        ("a filter that hides it", |stage| {
            stage.app().tab_mut().set_filter("folder");
            stage.rest();
            stage.app().tab_mut().set_filter("");
        }),
        ("the box for all of them", |stage| {
            stage.app().tab_mut().set_filter("notes");
            stage.rest();
            let all = stage.called("checkbox", "Select all");
            stage.click(&all);
            stage.app().tab_mut().set_filter("");
        }),
    ];
    for (name, lets_go) in ways {
        for is_open in [true, false] {
            let mut stage = editing();
            let id = stage.app().panels.active();
            stage.press("ctrl home");
            stage.write("x");
            lets_go(&mut stage);
            stage.rest();
            assert!(!stage.chosen().contains(&"notes.txt".to_owned()), "{name}");
            if is_open {
                stage.window.update(|app, _| app.stop_editing(id));
            } else {
                stage
                    .window
                    .update(|app, tx| app.run(Command::ToggleInspector, tx));
            }
            stage.rest();
            stage.click("edit/yes");
            assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n", "{name}");
            let chosen = stage.chosen();
            assert!(
                !chosen.contains(&"notes.txt".to_owned()),
                "{name}, {is_open}: {chosen:?}"
            );
        }
    }
}

#[test]
fn the_way_back_from_an_edit_is_a_button_with_a_ground() {
    let mut stage = editing();
    let scheme = maia_desktop::appearance::Scheme::Light;
    crate::scenes::manner::put_on(stage.app(), scheme, [0.0, 0.47, 0.83]);
    stage.press("ctrl home");
    stage.write("x");
    stage.press("escape");
    let ground = |key: &str| {
        let elements = stage.window.elements();
        let mut buttons = elements.iter();
        buttons
            .find(|el| el.key.as_deref() == Some(key))
            .unwrap()
            .fill
    };
    assert_eq!(ground("edit/back"), ground("edit/no"));
}

/// Whether to save anyway is asked while one types on, and the Enter of a new line is no answer.
#[test]
fn enter_does_not_save_a_file_whose_other_names_keep_the_old_text() {
    let mut stage = editing();
    std::fs::hard_link(stage.path("notes.txt"), stage.path("other.txt")).unwrap();
    stage.press("ctrl home");
    stage.write("x");
    stage.press("ctrl s");
    assert!(stage.shows("Save Anyway"));
    stage.press("enter");
    assert!(!stage.shows("Save Anyway"));
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    stage.press("ctrl s");
    stage.click("edit/yes");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
}

#[test]
fn a_file_that_something_else_wrote_is_not_lost() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    std::fs::write(stage.path("notes.txt"), "newer").unwrap();
    stage.press("ctrl s");
    assert!(stage.shows("“notes.txt” has changed on the disk"));
    assert_eq!(on_disk(&stage), "newer");
    stage.click("edit/yes");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
}

#[test]
fn a_file_is_not_saved_when_the_one_before_cannot_be_kept() {
    let mut stage = editing();
    let trash = stage.folder.path().join("trash");
    // Something else has the place of the folder for what is thrown away.
    std::fs::remove_dir_all(&trash).unwrap();
    std::fs::write(&trash, "").unwrap();
    stage.press("ctrl home");
    stage.write("x");
    stage.press("ctrl s");
    assert!(stage.shows("Couldn't save notes.txt: "));
    assert!(stage.shows("Not saved"));
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    std::fs::remove_file(&trash).unwrap();
    stage.press("ctrl s");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert!(stage.shows("Saved notes.txt"));
}

#[test]
fn the_window_does_not_close_over_a_change() {
    let mut stage = editing();
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
    stage.press("ctrl home");
    stage.write("x");
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.rest();
    assert!(stage.shows("“notes.txt” has changes not saved"));
    stage.click("quit/yes");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
}

/// `notes.txt` with an `x` before its text, which is being saved on such a disk.
fn saving() -> (Stage, Vec<Sender<()>>) {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    let disk = slow_disk(&mut stage);
    stage.strike("ctrl s");
    stage.window.frame(0.01);
    (stage, disk)
}

#[test]
fn the_window_waits_for_what_is_being_saved() {
    let (mut stage, disk) = saving();
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    assert!(stage.app().over.dialog.is_none(), "there is nothing to ask");
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    let is_asked = stage.app().over.dialog.is_some();
    assert!(is_asked, "whoever closes it twice does not want to wait");
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    drop(disk);
    stage.rest();
    assert!(stage.shows("Saving “notes.txt” is not done yet"));
    stage.click("ask/1");
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
}

#[test]
fn a_window_that_goes_at_once_finishes_what_it_writes() {
    let (mut stage, disk) = saving();
    stage.app().quitting.quits = Quits::Now;
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
    maia_base::work::start("a slow disk", move || {
        std::thread::sleep(Duration::from_millis(50));
        drop(disk);
    });
    stage.app().finish();
    assert_eq!(on_disk(&stage), "xone lamp\ntwo lamps\n");
}

#[test]
fn what_is_typed_while_it_is_saved_is_saved_too() {
    let (mut stage, disk) = saving();
    let id = stage.app().panels.active();
    stage.app().edited(id).unwrap().text.insert(1, 'y');
    stage.strike("ctrl s");
    // It ends without a question once all of it is there.
    stage.strike("escape");
    stage.window.frame(0.01);
    drop(disk);
    stage.rest();
    assert_eq!(on_disk(&stage), "xyone lamp\ntwo lamps\n");
}

/// The text is not lost with the preview when it turns out that it could not be saved.
#[test]
fn an_edit_that_is_left_while_it_is_saved_waits_for_the_answer() {
    let (mut stage, disk) = saving();
    stage.strike("escape");
    stage.window.frame(0.01);
    assert!(
        stage.app().over.dialog.is_none(),
        "it is being saved already"
    );
    std::fs::write(stage.path("notes.txt"), "newer").unwrap();
    drop(disk);
    stage.rest();
    assert!(stage.shows("“notes.txt” has changed on the disk"));
    assert_eq!(text(&mut stage), "xone lamp\ntwo lamps\n");
    assert_eq!(on_disk(&stage), "newer");
}

/// The names and texts that were kept when the window had to go.
fn drafts(stage: &Stage) -> Vec<(String, String)> {
    let folder = stage.folder.path().join("state/unsaved");
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let one = |entry: std::fs::DirEntry| {
        let name = entry.file_name().into_string().unwrap();
        (name, std::fs::read_to_string(entry.path()).unwrap())
    };
    entries.map(one).collect()
}

/// Nobody can be asked when the computer is shut down.
#[test]
fn a_text_is_kept_when_the_session_ends() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    stage.app().finish();
    let kept = ("notes.txt".to_owned(), "xone lamp\ntwo lamps\n".to_owned());
    assert_eq!(drafts(&stage), [kept]);
    assert_eq!(on_disk(&stage), "one lamp\ntwo lamps\n");
    // The next window says so.
    stage.window.update(|app, _| app.tell_of_drafts());
    stage.rest();
    assert!(stage.shows("“notes.txt” was not saved"));
    stage.click("ask/no");
    // Somebody else kept the computer from being shut down, and the text is saved after all.
    let folder = stage.folder.path().join("state/unsaved");
    std::fs::write(folder.join("notes.txt"), "the same file").unwrap();
    stage.app().finish();
    let same = ("notes.txt".to_owned(), "the same file".to_owned());
    assert_eq!(drafts(&stage), [same], "it is never gone in between");
    stage.press("ctrl home");
    stage.write("y");
    stage.app().finish();
    let [(_, text)] = drafts(&stage).try_into().unwrap();
    assert_eq!(text, "yxone lamp\ntwo lamps\n", "only the newest");
    stage.press("ctrl s");
    stage.app().finish();
    assert_eq!(drafts(&stage), []);
    assert_eq!(on_disk(&stage), "yxone lamp\ntwo lamps\n");
}

#[test]
fn texts_that_were_kept_are_shown() {
    let mut stage = Stage::new(&["a.txt"]);
    let folder = stage.folder.path().join("state/unsaved");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["one.txt", "two.txt"] {
        std::fs::write(folder.join(name), "typed").unwrap();
    }
    stage.window.update(|app, _| app.tell_of_drafts());
    stage.rest();
    assert!(stage.shows("2 texts were not saved"));
    stage.click("ask/0");
    assert_eq!(stage.names(), ["one.txt", "two.txt"]);
}

#[test]
fn a_text_that_was_given_up_is_not_kept() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.rest();
    stage.click("quit/no");
    assert_eq!(stage.app().may_quit(), QuitResponse::Quit);
    stage.app().finish();
    assert_eq!(drafts(&stage), []);
}

#[test]
fn a_change_is_given_up_for_one_way_out_only() {
    let mut stage = editing();
    stage.press("ctrl home");
    stage.write("x");
    stage
        .window
        .update(|app, _| crate::files::scenes::chip(app));
    stage.rest();
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.rest();
    stage.click("quit/no");
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.rest();
    assert!(stage.shows("3 jobs are not done yet"));
    stage.click("ask/no");
    assert_eq!(stage.app().may_quit(), QuitResponse::Defer);
    stage.rest();
    assert!(stage.shows("“notes.txt” has changes not saved"));
}

#[test]
fn words_are_found_and_replaced() {
    let mut stage = editing();
    stage.press("ctrl h");
    stage.write("lamp");
    assert!(stage.shows("1 of 2"));
    let id = stage.app().panels.active();
    stage.app().inspect.typed_mut(id).replace.text = "light".into();
    let replace = stage.called("button", "Replace");
    stage.click(&replace);
    assert_eq!(text(&mut stage), "one light\ntwo lamps\n");
    let all = stage.called("button", "All");
    stage.click(&all);
    assert_eq!(text(&mut stage), "one light\ntwo lights\n");
    assert!(stage.shows("Replaced 1"));
}

#[test]
fn there_is_room_for_words_in_a_narrow_panel() {
    for width in [700.0, 1400.0] {
        let mut stage = Stage::sized((width, 500.0), &["notes.txt"]);
        stage.choose("notes.txt");
        stage.press("shift f4");
        stage.press("ctrl h");
        stage.write("lamps");
        let [_, _, wide, _] = stage.rect("inspector/2/find");
        assert!(
            wide >= 36.0,
            "{wide} beside the count in a window of {width}"
        );
        let [_, _, wide, _] = stage.rect("inspector/2/replace");
        assert!(wide >= 120.0, "{wide} in a window of {width}");
        // The text begins below the buttons.
        let [_, top, _, high] = stage.rect("replace-all");
        assert!(stage.rect("edit")[1] >= top + high);
    }
}

#[test]
fn what_cannot_be_edited_says_why() {
    let mut stage = Stage::new(&["folder/", "big.txt"]);
    std::fs::write(stage.path("big.txt"), "a\n".repeat(200_000)).unwrap();
    stage.run(Command::Refresh);
    stage.choose("folder");
    stage.press("shift f4");
    assert!(stage.shows("Can't edit folder: "));
    stage.choose("big.txt");
    stage.press("shift f4");
    assert!(stage.shows("Can't edit big.txt: "));
}
