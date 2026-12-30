//! The command bar of the style of Windows: it does what it says, in the panel that it is in, and
//! asks what the same commands ask elsewhere.

use maia_base::can;
use maia_config::Command;
use maia_desktop::appearance::Scheme;

use super::Stage;
use crate::panels::Id;
use crate::scenes::manner::put_on;

pub const WIDE: (f32, f32) = (1000.0, 700.0);

/// A window in the style, on files called so.
pub fn styled(size: (f32, f32), files: &[&str]) -> Stage {
    let mut stage = Stage::sized(size, files);
    put_on(stage.app(), Scheme::Light, [0.0, 0.47, 0.83]);
    stage.rest();
    stage
}

/// The button of the command bar for `command`: whether it can be pressed. `None` when there is
/// no such button.
pub fn works(stage: &Stage, command: Command) -> Option<bool> {
    let end = format!("/bar/{}", command.info().id);
    let elements = stage.window.elements();
    let mut keyed = elements.iter().filter(|el| !el.exiting);
    let button = keyed.find(|el| el.key.as_ref().is_some_and(|key| key.ends_with(&end)));
    button.map(|button| !button.disabled)
}

fn press(stage: &mut Stage, command: Command) {
    let key = format!("{}/bar/{}", stage.app().panels.active(), command.info().id);
    stage.click(&key);
}

/// Whether the button for `command` in the panel `id` can be pressed.
fn works_in(stage: &Stage, id: Id, command: Command) -> Option<bool> {
    let key = key(id, command);
    let elements = stage.window.elements();
    let button = elements
        .iter()
        .find(|el| !el.exiting && el.key.as_ref() == Some(&key));
    button.map(|button| !button.disabled)
}

fn key(id: Id, command: Command) -> String {
    format!("{id}/bar/{}", command.info().id)
}

/// Shows the folder at `path` in the panel `id`.
fn go(stage: &mut Stage, id: Id, path: std::path::PathBuf) {
    stage.app().go(id, crate::tab::Moment::new(path));
    stage.rest();
}

/// The left panel on `left` and the right one on `right`, which has the keyboard, and in each this
/// file chosen.
fn split(files: &[&str], left: &str, right: &str) -> (Stage, [Id; 2]) {
    let mut stage = styled((1400.0, 700.0), files);
    let first = stage.app().panels.active();
    stage.run(Command::SplitRight);
    let second = stage.app().panels.active();
    assert_ne!(first, second);
    for (id, path) in [(first, left), (second, right)] {
        let (folder, name) = path.split_once('/').unwrap();
        let folder = stage.path(folder);
        go(&mut stage, id, folder);
        stage.app().panels.focus(id);
        stage.select(&[name]);
        stage.rest();
    }
    (stage, [first, second])
}

#[test]
fn in_a_split_each_bar_is_for_its_own_panel() {
    let files = ["l/one.txt", "l/two.txt", "r/three.txt", "r/four.txt"];
    let of_files = [Command::Cut, Command::Copy, Command::Rename, Command::Trash];
    for command in of_files {
        let (mut stage, [left, right]) = split(&files, "l/one.txt", "r/three.txt");
        // The right one has the keyboard. The left one can do as much.
        assert_eq!(stage.app().panels.active(), right);
        for id in [left, right] {
            assert_eq!(works_in(&stage, id, command), Some(true), "{command:?}");
        }
        stage.click(&key(left, command));
        assert_eq!(stage.app().panels.active(), left);
        match command {
            Command::Trash => {
                stage.comes_to("it is in the trash", |stage| !stage.is("l/one.txt"));
                assert_eq!(stage.trashed(), 1);
            }
            Command::Rename => {
                let rename = stage.app().underway.rename.as_ref();
                assert!(rename.is_some_and(|it| it.path.ends_with("l/one.txt")));
            }
            _ => {
                let copied = stage.copied();
                assert!(copied.contains("one.txt") && !copied.contains("three.txt"));
            }
        }
        for name in ["l/two.txt", "r/three.txt", "r/four.txt"] {
            assert!(stage.is(name), "{command:?} {name}");
        }
        // What was chosen on the other side still is.
        stage.app().panels.focus(right);
        assert_eq!(stage.chosen(), ["three.txt"]);
    }
}

#[test]
fn a_button_is_grey_where_its_own_panel_cannot_do_it() {
    let files = ["l/one.txt", "r/three.txt"];
    let (mut stage, [left, right]) = split(&files, "l/one.txt", "r/three.txt");
    let of_files = [Command::Cut, Command::Copy, Command::Rename, Command::Trash];
    // Nothing is chosen on the left while something is on the right, which has the keyboard.
    stage.app().tab_of_mut(left).unwrap().choice.clear();
    stage.rest();
    for command in of_files {
        assert_eq!(works_in(&stage, left, command), Some(false), "{command:?}");
        assert_eq!(works_in(&stage, right, command), Some(true), "{command:?}");
        stage.click(&key(left, command));
    }
    assert!(stage.is("l/one.txt") && stage.is("r/three.txt"));
    assert_eq!((stage.trashed(), stage.copied()), (0, String::new()));
    // No folder: nothing can be made or put there, as the menus and the keys say too.
    go(&mut stage, left, crate::place::COMPUTER.into());
    assert_eq!(works_in(&stage, left, Command::Paste), Some(false));
    assert_eq!(works_in(&stage, right, Command::Paste), Some(true));
    for id in [left, right] {
        stage.app().panels.focus(id);
        for command in of_files.into_iter().chain([Command::Paste]) {
            let app = stage.app();
            assert_eq!(app.can_in(id, command), app.can(command), "{command:?}");
        }
    }
}

#[test]
fn what_is_copied_on_the_left_is_pasted_on_the_right_with_one_press_each() {
    let files = ["l/one.txt", "r/three.txt"];
    let (mut stage, [left, right]) = split(&files, "l/one.txt", "r/three.txt");
    stage.click(&key(left, Command::Copy));
    assert_eq!(stage.app().panels.active(), left);
    stage.click(&key(right, Command::Paste));
    assert_eq!(stage.app().panels.active(), right);
    stage.comes_to("it is pasted", |stage| stage.is("r/one.txt"));
    assert!(stage.is("l/one.txt") && !stage.is("l/three.txt"));
    // What is new is made where its button was pressed, too.
    stage.click(&format!("{left}/new"));
    let line = stage.called("menuitem", "New Folder");
    stage.click(&line);
    stage.comes_to("it is made", |stage| stage.is("l/New folder"));
    assert!(!stage.is("r/New folder"));
}

#[test]
fn a_name_that_is_typed_in_one_panel_is_not_the_one_the_other_panel_means() {
    let files = ["l/one.txt", "r/three.txt"];
    let (mut stage, [left, right]) = split(&files, "l/one.txt", "r/three.txt");
    stage.click(&key(left, Command::Rename));
    stage.write("first.txt");
    stage.click(&key(right, Command::Rename));
    stage.comes_to("the other one is named", |stage| {
        let rename = stage.app().underway.rename.as_ref();
        rename.is_some_and(|it| it.path.ends_with("r/three.txt"))
    });
    assert!(stage.is("r/three.txt"));
}

#[test]
fn a_button_whose_panel_is_gone_does_nothing_in_the_other() {
    let files = ["l/one.txt", "r/three.txt"];
    let (mut stage, [left, right]) = split(&files, "l/one.txt", "r/three.txt");
    let (x, y) = stage.at(&key(right, Command::Trash));
    stage.window.pointer_move(x, y);
    stage.window.pointer_down(x, y);
    // As by a key, before the next picture is drawn.
    let app = stage.app();
    app.panels.focus(right);
    app.close_panel(right);
    assert_eq!(stage.app().panels.active(), left);
    stage.window.pointer_up(x, y);
    stage.rest();
    assert!(stage.is("l/one.txt") && stage.is("r/three.txt"));
    assert_eq!(stage.trashed(), 0);
}

#[test]
fn a_double_click_does_it_once() {
    let mut stage = styled(WIDE, &["a.txt", "b.txt", "c.txt", "d/"]);
    let id = stage.app().panels.active();
    let twice = |stage: &mut Stage, command: Command| {
        let at = stage.at(&key(id, command));
        stage.double_click(at);
    };
    stage.select(&["a.txt"]);
    stage.rest();
    twice(&mut stage, Command::Trash);
    stage.comes_to("it is in the trash", |stage| !stage.is("a.txt"));
    stage.pause();
    assert!(stage.is("b.txt") && stage.trashed() == 1);
    // The keyboard went on to it, and another press takes it.
    assert_eq!(stage.app().tab().targets(), [stage.path("b.txt")]);
    twice(&mut stage, Command::Copy);
    twice(&mut stage, Command::Paste);
    stage.comes_to("it is pasted", |stage| stage.names().len() > 3);
    stage.pause();
    assert_eq!(stage.names().len(), 4, "one more: {:?}", stage.names());
    press(&mut stage, Command::Trash);
    stage.pause();
    assert_eq!(stage.trashed(), 2);
}

/// A window on the trash, in which `count` files are.
fn in_the_trash(count: usize) -> Stage {
    let names: Vec<String> = (0..count).map(|at| format!("{at}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = styled(WIDE, &names);
    stage.run(Command::SelectAll);
    stage.rest();
    press(&mut stage, Command::Trash);
    stage.comes_to("they are in the trash", |stage| stage.trashed() == count);
    let (id, bin) = (
        stage.app().panels.active(),
        stage.app().engines.around.bin.front(),
    );
    go(&mut stage, id, bin);
    stage.comes_to("they are listed", |stage| stage.names().len() == count);
    stage
}

#[test]
fn in_the_trash_the_bar_has_what_can_be_done_there() {
    // Where it can't be listed, the system shows it.
    if !can::TRASH {
        return;
    }
    let mut stage = in_the_trash(2);
    let of_folders = [
        Command::Cut,
        Command::Copy,
        Command::Paste,
        Command::Rename,
        Command::Trash,
    ];
    for command in of_folders {
        assert_eq!(works(&stage, command), None, "{command:?}");
    }
    assert!(!stage.shows("New"));
    assert!(stage.shows("Restore") && stage.shows("Empty"));
    let of_files = [Command::RestoreTrash, Command::DeletePermanent];
    for command in of_files {
        assert_eq!(works(&stage, command), Some(false), "nothing is chosen");
    }
    assert_eq!(works(&stage, Command::EmptyTrash), Some(true));
    stage.called("button", "Delete Permanently…");
    stage.called("button", Command::EmptyTrash.info().title);
    let one = stage.names()[0].clone();
    stage.select(&[&one]);
    stage.rest();
    for command in of_files {
        assert_eq!(works(&stage, command), Some(true), "{command:?}");
    }
    // A double click brings back one of them, and it is where it was.
    let id = stage.app().panels.active();
    let at = stage.at(&key(id, Command::RestoreTrash));
    stage.double_click(at);
    stage.comes_to("it is back", |stage| stage.trashed() == 1);
    stage.pause();
    assert_eq!(stage.trashed(), 1);
    assert_ne!(stage.is("0.txt"), stage.is("1.txt"));
}

#[test]
fn nothing_in_the_trash_goes_for_good_without_a_question() {
    // Where it can't be listed, the system shows it.
    if !can::TRASH {
        return;
    }
    for (command, goes) in [(Command::DeletePermanent, 1), (Command::EmptyTrash, 3)] {
        let mut stage = in_the_trash(3);
        let one = stage.names()[0].clone();
        stage.select(&[&one]);
        stage.rest();
        press(&mut stage, command);
        stage.sees("This cannot be undone");
        assert_eq!(stage.names().len(), 3, "{command:?}");
        stage.click("ask/no");
        stage.pause();
        assert_eq!(stage.names().len(), 3, "{command:?}");
        // Nor does a double click answer it.
        let id = stage.app().panels.active();
        let at = stage.at(&key(id, command));
        stage.double_click(at);
        stage.sees("This cannot be undone");
        stage.pause();
        assert_eq!(stage.names().len(), 3, "{command:?}");
        stage.click("ask/0");
        stage.comes_to("they are gone", |stage| stage.names().len() == 3 - goes);
        stage.pause();
        assert_eq!(stage.names().len(), 3 - goes, "{command:?}");
        assert!((0..3).all(|at| !stage.is(&format!("{at}.txt"))));
    }
}

/// A window that looks into `old.zip` with `top.txt` in it. `None` where nothing can make one.
fn in_an_archive() -> Option<Stage> {
    let mut stage = styled(WIDE, &["top.txt", "new.txt"]);
    if !stage.lend(&["bsdtar", "7z"]) {
        return None;
    }
    let (top, zip) = (stage.path("top.txt"), stage.path("old.zip"));
    let task = maia_ops::Task::Compress {
        sources: vec![top.clone()],
        to: zip.clone(),
        level: maia_ops::archive::Level::Fast,
        password: None,
    };
    stage.window.update(|app, _| app.start(task, None));
    stage.comes_to("it is made", |stage| stage.is("old.zip"));
    std::fs::remove_file(top).unwrap();
    let id = stage.app().panels.active();
    go(&mut stage, id, zip);
    stage.comes_to("it is read", |stage| stage.names() == ["top.txt"]);
    Some(stage)
}

#[test]
fn in_an_archive_the_bar_has_what_can_be_done_there() {
    let Some(mut stage) = in_an_archive() else {
        return;
    };
    let of_files = [Command::Copy, Command::Rename, Command::DeletePermanent];
    for is_chosen in [false, true] {
        if is_chosen {
            stage.select(&["top.txt"]);
            stage.rest();
        }
        assert_eq!(works(&stage, Command::Paste), Some(true));
        for command in of_files {
            assert_eq!(works(&stage, command), Some(is_chosen), "{command:?}");
        }
        // Nothing there goes to the trash, and nothing is taken out by cutting it.
        for command in [Command::Trash, Command::Cut, Command::RestoreTrash] {
            assert_eq!(works(&stage, command), None, "{command:?}");
        }
    }
    press(&mut stage, Command::Rename);
    stage.write("other");
    stage.press("enter");
    stage.comes_to("it has its name", |stage| stage.names() == ["other.txt"]);
    stage.select(&["other.txt"]);
    stage.rest();
    press(&mut stage, Command::DeletePermanent);
    stage.comes_to("it is gone", |stage| stage.names().is_empty());
    assert!(stage.is("old.zip") && stage.is("new.txt"));
}

#[test]
fn what_is_copied_beside_an_archive_is_pasted_into_it() {
    let Some(mut stage) = in_an_archive() else {
        return;
    };
    let (id, zip) = (stage.app().panels.active(), stage.path("old.zip"));
    let home = stage.path("");
    go(&mut stage, id, home);
    stage.select(&["new.txt"]);
    stage.rest();
    press(&mut stage, Command::Copy);
    go(&mut stage, id, zip);
    press(&mut stage, Command::Paste);
    stage.comes_to("it is in it", |stage| {
        stage.names() == ["new.txt", "top.txt"]
    });
    assert!(stage.is("new.txt"));
}

#[test]
fn the_view_says_that_it_is_saved_and_has_the_quick_menu() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let id = stage.app().panels.active();
    let view = format!("{id}/view");
    let label = |stage: &Stage| {
        let all = stage.window.elements();
        let button = all.into_iter().find(|el| el.key.as_ref() == Some(&view));
        button.unwrap().label.unwrap()
    };
    assert_eq!(label(&stage), "View");
    stage.right_click(&view);
    let quick = stage.labels("menuitem");
    stage.press("escape");
    stage.run(Command::QuickMenu);
    assert!(!quick.is_empty() && quick == stage.labels("menuitem"));
    stage.press("escape");
    stage.run(Command::SavedView);
    let line = stage.called("menuitemcheckbox", "For This Folder");
    stage.click(&line);
    stage.comes_to("it is saved", |stage| stage.app().tab().scope.is_some());
    stage.rest();
    assert_eq!(label(&stage), "View, saved for this folder");
}

#[test]
fn a_button_says_while_its_menu_is_open() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let id = stage.app().panels.active();
    let expanded = |stage: &Stage, button: &str| {
        let key = format!("{id}/{button}");
        let all = stage.window.elements();
        let button = all.into_iter().find(|el| el.key.as_ref() == Some(&key));
        button.unwrap().expanded
    };
    let all = ["new", "sort", "view", "more"];
    for button in all {
        assert!(all.iter().all(|it| expanded(&stage, it) == Some(false)));
        stage.click(&format!("{id}/{button}"));
        for it in all {
            assert_eq!(expanded(&stage, it), Some(it == button), "{button} {it}");
        }
        stage.press("escape");
    }
}

#[test]
fn the_command_bar_does_what_it_says_and_is_grey_when_it_cannot() {
    let mut stage = styled(WIDE, &["a.txt", "b.txt", "d/"]);
    let of_files = [Command::Cut, Command::Copy, Command::Rename, Command::Trash];
    for command in of_files {
        assert_eq!(works(&stage, command), Some(false), "nothing is chosen");
    }
    stage.select(&["a.txt"]);
    stage.rest();
    for command in of_files {
        assert_eq!(works(&stage, command), Some(true), "{command:?}");
    }
    press(&mut stage, Command::Copy);
    assert!(stage.copied().contains("a.txt"));
    let inside = stage.path("d");
    stage.window.update(|app, _| {
        let id = app.panels.active();
        app.go(id, crate::tab::Moment::new(inside));
    });
    stage.rest();
    stage.comes_to("it can be pasted", |stage| {
        works(stage, Command::Paste) == Some(true)
    });
    press(&mut stage, Command::Paste);
    stage.comes_to("it is pasted", |stage| stage.is("d/a.txt"));
    stage.comes_to("it is listed", |stage| stage.names() == ["a.txt"]);
    stage.select(&["a.txt"]);
    stage.rest();
    press(&mut stage, Command::Trash);
    stage.comes_to("it is in the trash", |stage| !stage.is("d/a.txt"));
    assert!(stage.is("a.txt") && stage.trashed() == 1);
}

#[test]
fn the_command_bar_opens_what_is_new_the_order_and_the_view() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let id = stage.app().panels.active();
    for (button, line) in [("new", "New Folder"), ("sort", "Size"), ("view", "Columns")] {
        assert!(!stage.shows(line) || button == "sort");
        stage.click(&format!("{id}/{button}"));
        assert!(stage.app().over.popup.is_some(), "{button}");
        let lines = stage.labels("menuitem");
        let checked = stage.labels("menuitemcheckbox");
        let has = |line: &str| lines.iter().chain(&checked).any(|it| it.starts_with(line));
        assert!(has(line), "{button}: {lines:?} {checked:?}");
        stage.press("escape");
        assert!(stage.app().over.popup.is_none());
    }
}

#[test]
fn the_command_bar_gives_way_and_can_be_switched_off() {
    // What is said beside a sign takes its room first, and the whole bar goes when it must.
    let words = |stage: &Stage| stage.shows("Sort");
    let wide = styled(WIDE, &["a.txt"]);
    assert!(words(&wide) && works(&wide, Command::Cut).is_some());
    let narrow = styled((700.0, 600.0), &["a.txt"]);
    assert!(!words(&narrow) && works(&narrow, Command::Cut).is_some());
    let narrowest = styled((500.0, 600.0), &["a.txt"]);
    assert_eq!(works(&narrowest, Command::Cut), None);
    let low = styled((1000.0, 320.0), &["a.txt"]);
    assert_eq!(works(&low, Command::Cut), None);

    let mut off = wide;
    off.app().settings.command_bar = false;
    off.app().settings_changed();
    off.rest();
    assert_eq!(works(&off, Command::Cut), None);
    // The way to look at the list in another way is back in the bar of the path.
    let id = off.app().panels.active();
    off.click(&format!("{id}/view"));
    assert!(off.app().over.popup.is_some());
}
