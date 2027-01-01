use maia_base::{bin, can};

use super::*;

/// Opens something that hangs on a part of the window.
type Opens = fn(&mut Stage);

/// The lines of the menus that are open, from the first menu to the last.
fn lines(stage: &Stage) -> Vec<String> {
    let mut lines = stage.labels("menuitem");
    lines.extend(stage.labels("menuitemcheckbox"));
    lines
}

fn has(stage: &Stage, line: &str) -> bool {
    lines(stage).iter().any(|label| label == line)
}

/// Goes to `name` and opens its menu with the keyboard.
fn menu_of(stage: &mut Stage, name: &str) {
    let path = stage.path(name);
    stage.app().tab_mut().choose_path(&path);
    stage.rest();
    stage.run(Command::ContextMenu);
}

#[test]
fn the_menu_of_a_file_is_found_by_typing() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    menu_of(&mut stage, "a.txt");
    assert!(has(&stage, "Copy As") && has(&stage, "Properties"));
    stage.write("rena");
    assert_eq!(lines(&stage)[0], "Rename");
    stage.press("escape");
    assert!(has(&stage, "Copy As"), "the first Escape only clears it");
    stage.write("dupl");
    stage.press("enter");
    assert!(stage.app().over.popup.is_none() && stage.is("a (1).txt"));
}

#[test]
fn the_menu_of_all_that_is_chosen_needs_no_cursor() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    stage.press("ctrl a");
    stage.press("shift f10");
    assert!(has(&stage, "Copy As") && !has(&stage, "New Folder"));
    // It hangs at the first of them.
    let [_, top, ..] = place(&stage);
    let first = stage.item("a.txt");
    assert!(top - stage.at(&first).1 < 40.0);
}

#[test]
fn the_keys_for_it_open_the_menu_of_what_is_chosen() {
    for key in ["menu", "shift f10"] {
        let mut stage = Stage::new(&["a.txt"]);
        stage.press("down");
        stage.press(key);
        assert!(has(&stage, "Copy As"), "{key}");
    }
}

#[test]
fn the_keyboard_goes_into_menus_and_out_again() {
    let mut stage = Stage::new(&["a.txt"]);
    let id = stage.app().panels.active();
    stage.window.update(|app, tx| app.view_menu(id, tx));
    stage.rest();
    // A letter goes to the line that begins with it, and again to the next: Stack, Sort By.
    stage.press("s");
    stage.press("s");
    assert!(!has(&stage, "Date Created"));
    stage.press("right");
    assert!(has(&stage, "Date Created"));
    stage.press("left");
    assert!(!has(&stage, "Date Created") && has(&stage, "Details"));
    stage.press("enter");
    stage.press("down");
    stage.press("enter");
    assert!(stage.app().over.popup.is_none());
    assert_eq!(
        stage.app().tab().settings.sort,
        maia_fs::look::SortKey::Size
    );
    stage.window.update(|app, tx| app.view_menu(id, tx));
    stage.rest();
    stage.press("s");
    stage.press("s");
    stage.press("enter");
    stage.press("escape");
    assert!(
        stage.app().over.popup.is_some(),
        "Escape leaves one at a time"
    );
    stage.press("escape");
    assert!(stage.app().over.popup.is_none());
}

#[test]
fn a_menu_in_the_menu_opens_under_the_pointer() {
    let mut stage = Stage::new(&["a.txt"]);
    let id = stage.app().panels.active();
    stage.window.update(|app, tx| app.view_menu(id, tx));
    stage.rest();
    let order = stage.called("menuitem", "Sort By");
    stage.hover(&order, 0.0);
    assert!(has(&stage, "Date Created"), "at once");
    let size = stage.called("menuitemcheckbox", "Size");
    // The way there passes over the line below, which does not close it.
    let group = stage.called("menuitem", "Group By");
    let (x, y) = stage.at(&group);
    stage.window.pointer_move(x + 60.0, y);
    stage.window.frame(FRAME);
    stage.hover(&size, 0.3);
    assert!(has(&stage, "Date Created"));
    // Straight down is on the way to nothing but the line itself.
    stage.hover(&order, 0.3);
    assert!(has(&stage, "Ascending"));
    stage.hover(&group, 0.0);
    assert!(!has(&stage, "Ascending"), "it is gone at once");
    stage.hover(&order, 0.0);
    stage.click(&size);
    assert_eq!(
        stage.app().tab().settings.sort,
        maia_fs::look::SortKey::Size
    );
}

#[test]
fn the_view_menu_sets_the_size_and_stays_open() {
    let mut stage = Stage::new(&["a.txt"]);
    let id = stage.app().panels.active();
    stage.window.update(|app, tx| app.view_menu(id, tx));
    stage.rest();
    let size = stage.called("slider", "Icon size");
    let (x, y) = stage.at(&size);
    stage.window.pointer_move(x, y);
    stage.window.pointer_down(x, y);
    stage.window.pointer_move(x + 400.0, y);
    stage.window.pointer_up(x + 400.0, y);
    stage.rest();
    assert_eq!(stage.app().tab().mode(), crate::list::Mode::Tiles(144.0));
    assert!(has(&stage, "Extra Large Icons"), "the menu is still there");
}

#[test]
fn a_line_that_is_pinned_stands_first_the_next_time() {
    let mut stage = Stage::new(&["a.txt"]);
    menu_of(&mut stage, "a.txt");
    stage.write("7-zip");
    stage.press("ctrl d");
    assert_eq!(stage.app().saved.pinned_ctx, ["compress_7z"]);
    stage.press("escape");
    stage.press("escape");
    menu_of(&mut stage, "a.txt");
    assert_eq!(lines(&stage)[0], "7-Zip, Compress");
    stage.press("ctrl d");
    assert_eq!(stage.app().saved.pinned_ctx, [""; 0]);
    assert_eq!(lines(&stage)[0], "Open");
}

#[test]
fn the_row_of_signs_is_reached_with_the_keyboard() {
    let mut stage = Stage::new(&["a.txt"]);
    menu_of(&mut stage, "a.txt");
    // Up from the first line goes to the signs, and right along them.
    stage.press("up");
    stage.press("right");
    stage.press("right");
    stage.press("right");
    stage.press("enter");
    assert!(stage.is("a (1).txt"), "Duplicate is the fourth");
}

#[test]
fn a_folder_is_offered_only_what_there_is_to_bring() {
    let mut stage = Stage::new(&["a.txt", "Work/"]);
    let lines = ["Paste from Earlier…", "Move Shelf Here", "Copy Shelf Here"];
    let menu_of_work = |stage: &mut Stage| {
        stage.go("Work");
        stage.run(Command::ContextMenu);
        assert!(has(stage, "New Folder"));
        let offered = lines.map(|line| has(stage, line));
        stage.press("escape");
        stage.press("alt up");
        offered
    };
    assert_eq!(menu_of_work(&mut stage), [false; 3]);
    let file = stage.path("a.txt");
    stage.app().tab_mut().choose_path(&file);
    stage.rest();
    stage.press("ctrl c");
    stage.run(Command::AddToShelf);
    assert_eq!(menu_of_work(&mut stage), [true; 3]);
}

#[test]
fn a_folder_has_a_menu_of_its_own() {
    let mut stage = Stage::new(&["a.txt", "d/"]);
    stage.run(Command::ContextMenu);
    for line in ["New Folder", "View", "Sort By", "Group By", "Refresh"] {
        assert!(has(&stage, line), "{line}");
    }
    assert!(!has(&stage, "Compress"));
    stage.press("escape");
    menu_of(&mut stage, "d");
    assert!(has(&stage, "Open In") && has(&stage, "Add Bookmark"));
    stage.write("bookm");
    stage.press("enter");
    let marked = stage.path("d");
    assert!(stage.app().saved.bookmarks.contains(&marked));
}

#[test]
fn menus_are_drawn_where_the_bar_has_no_room_for_their_button() {
    let open: [Opens; 3] = [
        |stage| stage.run(Command::ContextMenu),
        |stage| stage.run(Command::QuickMenu),
        |stage| {
            let id = stage.app().panels.active();
            stage.window.update(|app, tx| app.view_menu(id, tx));
            stage.rest();
        },
    ];
    for (size, open) in [(420.0, 320.0), (1180.0, 760.0)]
        .into_iter()
        .flat_map(|size| open.map(|open| (size, open)))
    {
        let mut stage = Stage::sized(size, &[]);
        open(&mut stage);
        let key = match stage.app().over.popup.as_ref().map(|popup| &popup.hook) {
            Some(crate::popup::Hook::Under(key)) => key.clone(),
            _ => panic!("no menu under a button"),
        };
        assert!(stage.window.find(&key).is_some(), "{size:?}: no {key}");
    }
}

#[test]
fn a_menu_stays_on_screen_when_what_it_hangs_on_leaves() {
    let open: [(&str, Opens); 2] = [
        ("Use for Every Folder", |stage| {
            stage.run(Command::SavedView);
        }),
        ("Compress", |stage| {
            stage.select(&["a.txt"]);
            stage.run(Command::ContextMenu);
        }),
    ];
    for (line, open) in open {
        let mut stage = Stage::sized((900.0, 600.0), &["a.txt", "b/c.txt"]);
        open(&mut stage);
        stage.sees(line);
        // As a window that is put beside others becomes.
        stage.window.set_viewport((230.0, 600.0), 1.0);
        stage.rest();
        stage.window.update(|app, _| {
            let id = app.panels.active();
            app.go(id, crate::tab::Moment::new(app.tab().path.join("b")));
        });
        stage.rest();
        stage.sees(line);
        let shown = stage.window.elements();
        let shown = shown.iter().find(|el| el.label.as_deref() == Some(line));
        let [x, y, wide, high] = shown.unwrap().rect;
        assert!(x >= 0.0 && x + wide <= 230.0, "{line}: {x} {wide}");
        // One that hangs on nothing has a place too, but it is not drawn there.
        let there = stage.window.element_at(x + wide / 2.0, y + high / 2.0);
        assert!(
            there.is_some_and(|el| el.path.contains("/popup/")),
            "{line}"
        );
    }
}

#[test]
fn what_is_in_a_folder_is_shown_though_the_name_it_hangs_on_has_left() {
    let mut stage = Stage::new(&["a.txt", "b/c.txt"]);
    let folder = stage.path("b");
    stage.window.update(|app, _| {
        let id = app.panels.active();
        app.look_below(id, "gone".into(), &folder, None);
    });
    stage.sees("c.txt");
    let [x, y, ..] = stage.rect("below");
    assert!(x > 0.0 && y > 0.0);
}

#[test]
fn menus_offer_only_what_fits() {
    let mut stage = Stage::new(&["a.png", "b.png", "c.flac", "d.zip"]);
    let offered = |stage: &mut Stage, name: &str| {
        menu_of(stage, name);
        let lines = lines(stage);
        stage.press("escape");
        lines
    };
    let of = offered(&mut stage, "a.png");
    assert!(of.contains(&"Picture".into()) && of.contains(&"Convert".into()));
    let of = offered(&mut stage, "c.flac");
    assert!(!of.contains(&"Picture".into()) && of.contains(&"Edit Music Tags…".into()));
    let of = offered(&mut stage, "d.zip");
    assert!(of.contains(&"Extract Here".into()) && !of.contains(&"Convert".into()));
    stage.press("ctrl a");
    stage.run(Command::ContextMenu);
    let of = lines(&stage);
    assert!(of.contains(&"Batch Rename…".into()) && !of.contains(&"Picture".into()));
}

/// Where the menu that is open is: its left and top edge, its width and its height.
fn place(stage: &Stage) -> [f32; 4] {
    let elements = stage.window.elements();
    let menu = elements.iter().find(|el| {
        let key = el.key.as_deref().unwrap_or_default();
        !el.exiting && key.starts_with("menu/") && key.ends_with("/0")
    });
    menu.expect("a menu is open").rect
}

#[test]
fn a_press_with_the_other_button_opens_the_menu_there() {
    for size in [13.0, 18.0, 8.4] {
        let mut stage = Stage::new(&["a.txt", "b.txt"]);
        stage.app().settings.font_size = size;
        stage.rest();
        let name = stage.called("row", "b.txt");
        stage.right_click(&name);
        assert_eq!(stage.chosen(), ["b.txt"]);
        let (x, y) = stage.at(&name);
        let [left, top, wide, high] = place(&stage);
        // It opens to the left where it has no room to the right.
        let right = left + wide;
        assert!((x - left).abs() < 2.0 || (x - right).abs() < 2.0, "{x}");
        assert!((top - 2.0..top + high).contains(&y));
        let zoom = stage.app().zoom();
        assert!(right * zoom <= 1000.0 && top >= 0.0 && (top + high) * zoom <= 700.0);
    }
}

#[test]
fn a_menu_moves_up_to_show_all_of_it_and_stays_there_while_it_is_searched() {
    let mut stage = Stage::sized((1000.0, 760.0), &["a.txt", "b.txt"]);
    let side = stage.called("link", bin!());
    stage.right_click(&side);
    assert_eq!(has(&stage, concat!("Empty ", bin!(), "…")), can::TRASH);
    let [left, top, ..] = place(&stage);
    assert!(
        left > 20.0 && top > 100.0,
        "beside the place, not in a corner"
    );
    stage.press("escape");
    menu_of(&mut stage, "b.txt");
    let last = stage.at(&stage.called("menuitem", "Properties"));
    let [_, top, _, high] = place(&stage);
    assert!(
        last.1 < top + high - 10.0 && top + high < 756.0,
        "all of it"
    );
    stage.write("prop");
    assert_eq!(place(&stage)[1].round(), top.round());
    assert!(place(&stage)[3] < high / 2.0);
}

#[test]
fn tags_are_put_on_from_the_menu_and_taken_back() {
    let mut stage = Stage::new(&["a.txt"]);
    let file = stage.path("a.txt");
    menu_of(&mut stage, "a.txt");
    stage.write("green");
    stage.press("enter");
    assert_eq!(maia_fs::tags::read(&file), ["Green"]);
    menu_of(&mut stage, "a.txt");
    stage.write("new tag");
    stage.press("enter");
    stage.write("work");
    stage.press("enter");
    assert_eq!(maia_fs::tags::read(&file), ["Green", "work"]);
    stage.run(Command::Undo);
    assert_eq!(maia_fs::tags::read(&file), ["Green"]);
    menu_of(&mut stage, "a.txt");
    stage.write("green");
    stage.press("enter");
    assert_eq!(maia_fs::tags::read(&file), [""; 0]);
}

#[test]
fn an_action_of_the_persons_own_is_in_the_menu_and_asks_first() {
    let mut stage = Stage::new(&["a.txt", "b.png"]);
    stage.app().settings.custom_actions = vec![maia_config::settings::CustomAction {
        name: "Mark".into(),
        command: "cp %f %f.marked".into(),
        extensions: "txt".into(),
        confirm: true,
        ..Default::default()
    }];
    assert!(stage.lend(&["sh", "cp"]));
    menu_of(&mut stage, "b.png");
    assert!(!has(&stage, "Mark"));
    stage.press("escape");
    menu_of(&mut stage, "a.txt");
    stage.write("mark");
    stage.press("enter");
    assert!(stage.shows("Run “Mark” on 1 item?") && !stage.is("a.txt.marked"));
    stage.click("ask/0");
    stage.comes_to("it ran", |stage| stage.is("a.txt.marked"));
}

#[test]
fn pictures_can_be_looked_at_when_nothing_can_change_them() {
    let mut stage = Stage::new(&["a.png", "b.svg", "c.txt"]);
    for name in ["a.png", "b.svg"] {
        menu_of(&mut stage, name);
        let picture = stage.called("menuitem", "Picture");
        stage.click(&picture);
        assert!(has(&stage, "View Pictures") && has(&stage, "View Calendar"));
        // Nothing here changes an SVG, and few desktops show one behind everything.
        for line in ["Set as Wallpaper", "Rotate Left"] {
            assert_eq!(has(&stage, line), name == "a.png", "{line} of {name}");
        }
        stage.press("escape");
        stage.press("escape");
    }
    menu_of(&mut stage, "c.txt");
    assert!(!has(&stage, "Picture"));
}

#[test]
fn a_terminal_opens_in_the_folder_the_menu_is_about() {
    let mut stage = Stage::new(&["one/inner/", "one/a.txt"]);
    let out = stage.terminal_tool();
    stage.go("one");
    for (name, folder) in [("a.txt", "one"), ("inner", "one/inner")] {
        let item = stage.item(name);
        stage.right_click(&item);
        let line = stage.called("menuitem", "Open Terminal Here");
        stage.click(&line);
        let folder = stage.path(folder).display().to_string();
        let told = stage.written(&out);
        assert!(told.lines().any(|line| line == folder), "{told}");
        std::fs::remove_file(&out).unwrap();
    }
}

/// A click on a line of a menu is for the line, whatever sheet the menu lies over and however
/// that sheet came to be there.
#[test]
fn a_menu_over_a_sheet_that_came_back_gets_the_clicks() {
    type Open = fn(&mut App, &mut rune::Tx);
    let sheets: [(&str, Open); 4] = [
        ("options", |app, tx| app.run(Command::Options, tx)),
        ("palette", |app, tx| app.run(Command::Palette, tx)),
        ("programs", |app, tx| app.run(Command::OpenWith, tx)),
        ("tags", |app, _| app.open_labels()),
    ];
    for (name, open) in sheets {
        for times in 0..3 {
            let mut stage = Stage::new(&["a.txt"]);
            stage.select(&["a.txt"]);
            stage.window.update(open);
            stage.rest();
            for _ in 0..times {
                stage.window.update(|app, _| {
                    let over = crate::options::keys::KeyEditor::new(app, Command::Undo);
                    app.show_over(over);
                });
                stage.rest();
                stage.press("escape");
            }
            assert!(stage.app().over.dialog.is_some());
            stage.window.update(|app, tx| {
                let mut lines = crate::popup::Lines::new();
                let greet = maia_ui::Item::act("Greet");
                lines.line(greet, |app, _| app.notices.say("Hello"));
                let at = crate::popup::Hook::Point([64.0, 91.0]);
                app.open_menu(lines, Some(at), tx);
            });
            stage.rest();
            let line = stage.called("menuitem", "Greet");
            stage.click(&line);
            let seen = format!("{name}, back {times} times");
            assert!(stage.shows("Hello"), "{seen}: the line runs");
            assert!(stage.app().over.dialog.is_some(), "{seen}: the sheet stays");
        }
    }
}

#[test]
fn a_menu_asked_for_by_key_begins_at_its_first_line() {
    let mut stage = Stage::new(&["inner/", "inner/deep.txt"]);
    menu_of(&mut stage, "inner");
    stage.press("enter");
    stage.sees("deep.txt");
}

#[test]
fn a_menu_for_very_many_files_comes_like_one_for_three() {
    let names: Vec<String> = (0..20_000).map(|n| format!("{n:05}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&names);
    stage.comes_to("all of them", |stage| {
        stage.app().tab().view.items.len() == names.len()
    });
    stage.run(Command::SelectAll);
    let took = (0..3).map(|_| {
        let begun = std::time::Instant::now();
        stage
            .window
            .update(|app, tx| app.run(Command::ContextMenu, tx));
        begun.elapsed()
    });
    // Every line asks what is chosen. When each of them went through all of it, that was a second.
    let took = took.min().unwrap();
    assert!(took < std::time::Duration::from_millis(150), "{took:?}");
}

/// The key of the first menu that is open.
fn menu(stage: &Stage) -> Option<String> {
    let elements = stage.window.elements();
    let mut keys = elements.iter().filter_map(|el| el.key.clone());
    keys.find(|key| key.starts_with("menu/") && key.ends_with("/0"))
}

#[test]
fn a_menu_hangs_from_what_it_is_for_in_either_panel() {
    let mut stage = Stage::sized((1600.0, 1000.0), &["a.txt", "b.txt"]);
    stage.run(Command::SplitRight);
    let row = stage.item("a.txt");
    stage.click(&row);
    let [left, top, _, high] = stage.rect(&row);
    assert!(left > 800.0, "it is the one on the right");
    stage.press("menu");
    let [x, y, ..] = stage.rect(&menu(&stage).unwrap());
    let off = [x - left, y - top - high];
    assert!(off.iter().all(|off| off.abs() < 20.0), "{off:?}");
}

#[test]
fn a_press_that_closes_a_menu_opens_the_next_one_where_it_is() {
    let mut stage = Stage::sized((1600.0, 1000.0), &["a.txt", "b.txt"]);
    stage.right_click(&stage.item("b.txt"));
    // After a key it is no longer known where the pointer was.
    stage.press("down");
    let (x, y) = (900.0, 300.0);
    stage.window.pointer_move(x, y);
    stage.window.secondary_down(x, y);
    stage.window.secondary_up(x, y);
    stage.rest();
    let [left, top, ..] = stage.rect(&menu(&stage).unwrap());
    let off = [left - x, top - y];
    assert!(off.iter().all(|off| off.abs() < 20.0), "{off:?}");
}

#[test]
fn a_press_beside_a_menu_closes_it() {
    let mut stage = Stage::new(&["a.txt", "b.txt"]);
    let (one, other) = (stage.item("a.txt"), stage.item("b.txt"));
    let press = |stage: &mut Stage, x: f32, y: f32| {
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        stage.window.pointer_up(x, y);
        stage.rest();
    };
    for (x, y) in [(300.0, 620.0), (60.0, 620.0)] {
        stage.right_click(&one);
        // Between two of its lines, or at its edge, is still in it.
        let [left, top, ..] = stage.rect(&menu(&stage).unwrap());
        press(&mut stage, left + 2.0, top + 2.0);
        assert!(stage.app().over.popup.is_some());
        press(&mut stage, x, y);
        assert!(stage.app().over.popup.is_none(), "{x} {y}");
    }
    // What is asked for elsewhere is there at once.
    stage.right_click(&one);
    let first = menu(&stage);
    stage.right_click(&other);
    let second = menu(&stage);
    assert!(second.is_some() && first != second);
    assert_eq!(stage.chosen(), ["b.txt"]);
}

#[test]
fn only_one_program_is_offered_more_rights() {
    let files = ["SETUP.EXE", "a.txt", "folder.exe/", "run.bat"];
    let mut stage = Stage::new(&files);
    for (chosen, is_one) in [
        (&["SETUP.EXE"][..], true),
        (&["run.bat"], true),
        (&["a.txt"], false),
        (&["folder.exe"], false),
        (&["SETUP.EXE", "run.bat"], false),
        (&[], false),
    ] {
        stage.select(chosen);
        let offered = stage.app().can(Command::RunAsAdministrator);
        assert_eq!(offered, is_one && can::RUN_AS_ADMINISTRATOR, "{chosen:?}");
    }
}
