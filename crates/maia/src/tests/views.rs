//! Columns, the stack and pictures by day.

use std::path::is_separator;

use maia_config::Command;

use super::{FRAME, Stage};

/// The names in the column of the folder at `path` below the home folder, from the top.
fn column(stage: &Stage, path: &str) -> Vec<String> {
    let number = stage.window.state.tab().id;
    let folder = stage.path(path);
    let folder = folder
        .to_str()
        .unwrap()
        .trim_end_matches(is_separator)
        .to_owned();
    let within = format!("column/{number}/{folder}").replace('/', "%2F") + "/";
    let all = stage.window.elements();
    let rows = all.iter().filter(|el| {
        let row = el.path.split(&within).nth(1);
        !el.exiting && el.role == "option" && row.is_some_and(|row| row.starts_with("rows/"))
    });
    rows.filter_map(|el| el.label.clone()).collect()
}

/// The key of the item `name` in the column of `path`.
fn cell(stage: &Stage, path: &str, name: &str) -> String {
    let folder = stage.path(path);
    let folder = folder
        .to_str()
        .unwrap()
        .trim_end_matches(is_separator)
        .to_owned();
    let all = stage.window.elements();
    let within = folder.replace('/', "%2F") + "/rows";
    let mut found = all
        .iter()
        .filter(|el| !el.exiting && el.label.as_deref() == Some(name) && el.path.contains(&within));
    found.next().unwrap().path.clone()
}

impl Stage {
    /// The home folder as tabs have it.
    fn home(&self) -> std::path::PathBuf {
        self.folder.path().join("home")
    }
}

fn stage() -> Stage {
    let mut stage = Stage::sized(
        (1180.0, 760.0),
        &[
            "Work/Plans/house.txt",
            "Work/Plans/Old/first.txt",
            "Work/letter.txt",
            "Work/.hidden/inside.txt",
            "Music/song.txt",
        ],
    );
    stage.run(Command::ViewColumns);
    stage
}

#[test]
fn keys_go_through_the_columns() {
    let mut stage = stage();
    assert_eq!(stage.names(), ["Music", "Work"]);
    stage.press("down");
    assert_eq!(column(&stage, "Music"), ["song.txt"], "what is ahead");
    stage.press("down");
    assert_eq!(column(&stage, "Work"), ["Plans", "letter.txt"]);
    stage.press("right");
    assert_eq!(stage.window.state.tab().path, stage.path("Work"));
    assert_eq!(stage.chosen(), ["Plans"], "the first is chosen");
    assert_eq!(column(&stage, ""), ["Music", "Work"], "where it came from");
    assert_eq!(column(&stage, "Work/Plans"), ["Old", "house.txt"]);
    stage.press("down");
    stage.press("right");
    assert_eq!(
        stage.window.state.tab().path,
        stage.path("Work"),
        "a file stays"
    );
    stage.press("left");
    assert_eq!(stage.window.state.tab().path, stage.home());
    assert_eq!(stage.chosen(), ["Work"]);
}

#[test]
fn the_keys_go_on_from_the_first_item_before_one_is_chosen() {
    let mut stage = stage();
    stage.press("right");
    assert_eq!(stage.window.state.tab().path, stage.path("Music"));
    stage.press("left");
    stage.run(Command::ViewTree);
    stage.go("Work");
    stage.press("right");
    let plans = stage.path("Work/Plans");
    assert!(stage.window.state.tab().open.contains(&plans));
    stage.go("Music");
    stage.run(Command::ToggleSelection);
    assert_eq!(stage.chosen(), ["song.txt"]);
}

#[test]
fn a_press_in_another_column_goes_there_and_a_second_opens() {
    let mut stage = stage();
    stage.press("end");
    let work = stage.path("Work");
    let plans = cell(&stage, "Work", "Plans");
    let place = |stage: &Stage| {
        let all = stage.window.elements();
        let row = all.iter().find(|el| !el.exiting && el.path == plans);
        row.map(|row| row.rect)
    };
    let before = place(&stage);
    assert!(before.is_some());
    stage.click(&plans);
    assert_eq!(stage.window.state.tab().path, work);
    assert_eq!(stage.chosen(), ["Plans"]);
    // The very same row, and not another one in its place: the second press of two is for it.
    assert_eq!(place(&stage), before, "it stays under the pointer");
    // Twice, as fast as people do, and long after the last press.
    stage.press("left");
    for _ in 0..60 {
        stage.window.frame(FRAME);
    }
    let plans = cell(&stage, "Work", "Plans");
    let (x, y) = stage.at(&plans);
    stage.window.pointer_move(x, y);
    for _ in 0..2 {
        stage.window.pointer_down(x, y);
        stage.window.frame(FRAME);
        stage.window.pointer_up(x, y);
        stage.window.frame(FRAME);
    }
    stage.rest();
    assert_eq!(stage.window.state.tab().path, stage.path("Work/Plans"));
    // To the left again.
    let music = cell(&stage, "", "Music");
    stage.click(&music);
    assert_eq!(stage.chosen(), ["Music"]);
}

#[test]
fn a_hidden_folder_on_the_way_is_listed_where_the_way_goes_through_it() {
    let mut stage = stage();
    let inside = stage.path("Work/.hidden");
    stage.window.update(|app, _| {
        let id = app.panels.active();
        app.go(id, crate::tab::Moment::new(inside));
    });
    stage.rest();
    assert_eq!(column(&stage, "Work"), [".hidden", "Plans", "letter.txt"]);
}

#[test]
fn columns_follow_what_happens_in_their_folders() {
    let mut stage = stage();
    stage.press("end");
    std::fs::write(stage.path("Work/new.txt"), "x").unwrap();
    for _ in 0..200 {
        stage.rest();
        if column(&stage, "Work").contains(&"new.txt".to_owned()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("{:?}", column(&stage, "Work"));
}

#[test]
fn a_column_that_comes_back_shows_what_happened_meanwhile() {
    let mut stage = stage();
    stage.press("down");
    assert_eq!(column(&stage, "Music"), ["song.txt"]);
    stage.press("down");
    assert!(column(&stage, "Music").is_empty(), "nobody looks at it");
    std::fs::rename(stage.path("Music/song.txt"), stage.path("Music/air.txt")).unwrap();
    stage.press("up");
    stage.rest();
    assert_eq!(column(&stage, "Music"), ["air.txt"]);
}

#[test]
fn the_stack_goes_one_at_a_time() {
    let mut stage = Stage::new(&[
        "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt", "i.txt", "j.txt",
        "k.txt", "l.txt", "m.txt",
    ]);
    stage.run(Command::ViewStack);
    let middle = |stage: &Stage| {
        let tab = stage.window.state.tab();
        let id = tab.choice.cursor?;
        tab.item(id).map(|item| item.text().into_owned())
    };
    assert!(stage.shows("a.txt"), "the first until something is chosen");
    assert_eq!(middle(&stage), None);
    stage.press("right");
    assert_eq!(
        middle(&stage).as_deref(),
        Some("b.txt"),
        "the first was out"
    );
    stage.press("down");
    assert_eq!(middle(&stage).as_deref(), Some("c.txt"));
    stage.press("left");
    stage.press("up");
    assert_eq!(middle(&stage).as_deref(), Some("a.txt"));
    stage.press("pagedown");
    assert_eq!(middle(&stage).as_deref(), Some("k.txt"));
    stage.press("home");
    let beside = stage.item("b.txt");
    stage.click(&beside);
    assert_eq!(stage.chosen(), ["b.txt"]);
    // A notch of the wheel is one item, and the ticks lead to any.
    let (x, y) = stage.at(&stage.item("b.txt"));
    stage.window.pointer_move(x, y);
    let mut turn = rune::WheelEvent::new(0.0, -40.0).at(x, y);
    turn.ticks = Some(-1.0);
    stage.window.wheel_event(turn);
    stage.rest();
    assert_eq!(middle(&stage).as_deref(), Some("c.txt"));
    let (x, y) = stage.at("grip");
    let x = x + 74.0;
    stage.window.pointer_move(x, y);
    stage.rest();
    assert!(stage.labels("option").contains(&"c.txt".to_owned()));
    assert!(stage.window.find("peek").is_some(), "what is there");
    stage.window.pointer_down(x, y);
    stage.window.pointer_up(x, y);
    stage.rest();
    assert_eq!(middle(&stage).as_deref(), Some("m.txt"));
    stage.press("enter");
    stage.run(Command::ViewStack);
    assert!(!stage.window.state.tab().settings.stack_view);
}

#[test]
fn a_row_of_cards_stands_before_the_next_key_comes() {
    let names: Vec<String> = (10..60).map(|n| format!("{n}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&names);
    stage.run(Command::ViewStack);
    stage.press("right");
    for key in ["right", "pagedown"] {
        stage.strike(key);
        // Its name is there in the first frame, and cards move for 120 ms at most.
        stage.window.frame(FRAME);
        let chosen = stage.chosen();
        assert!(stage.shows(&chosen[0]), "{key}");
        let moving = (0..60).take_while(|_| stage.window.frame(FRAME)).count();
        assert!((1..=8).contains(&moving), "{key}: {moving} frames");
    }
}

#[test]
fn a_card_shows_what_is_in_a_folder() {
    let mut stage = Stage::new(&["Alps/", "Empty/", "notes.txt"]);
    std::fs::write(stage.path("Alps/a.jpg"), super::inspect::PHOTO).unwrap();
    stage.run(Command::ViewStack);
    stage.wait_until(|stage| stage.count("picture/") == 1);
}

#[test]
fn a_card_in_the_row_is_drawn_out_and_opened_in_one_go() {
    let mut stage = Stage::new(&["a/", "b/", "c/", "d/"]);
    stage.run(Command::ViewStack);
    stage.press("right");
    // What can be seen of the third: its upper edge, over the second.
    let [x, y, wide, _] = stage.rect(&stage.item("c"));
    stage.double_click((x + wide * 0.4, y + 4.0));
    assert_eq!(stage.window.state.tab().path, stage.path("c"));
}

#[test]
fn what_is_carried_lands_on_the_card_that_is_seen_there() {
    let mut stage = Stage::new(&["a/", "b/", "c/", "d.txt"]);
    stage.run(Command::ViewStack);
    stage.press("end");
    let from = stage.at(&stage.item("d.txt"));
    let [x, y, wide, high] = stage.rect(&stage.item("a"));
    stage.carry(from, (x + wide * 0.3, y + high * 0.5));
    assert!(stage.is("a/d.txt"), "and in no folder behind it");
}

/// The cards stand almost on top of each other, so what is let go over one of them could land in
/// a folder far behind it.
#[test]
fn a_press_that_is_held_or_slips_moves_nothing() {
    let names = ["Desktop", "Documents", "Music", "Pictures", "Videos"];
    let folders = names.map(|name| format!("{name}/"));
    let mut stage = Stage::new(&folders.each_ref().map(String::as_str));
    stage.run(Command::ViewStack);
    let press = |stage: &mut Stage, (x, y): (f32, f32), slip: [f32; 2]| {
        stage.window.pointer_move(x, y);
        stage.window.pointer_down(x, y);
        for _ in 0..60 {
            stage.window.frame(FRAME);
        }
        stage.window.pointer_move(x + slip[0], y + slip[1]);
        stage.window.frame(FRAME);
        stage.window.pointer_up(x + slip[0], y + slip[1]);
        stage.rest();
    };
    for front in 0..names.len() {
        for on in names {
            for slip in [[0.0, 0.0], [9.0, 4.0]] {
                stage.press("home");
                (0..front).for_each(|_| stage.press("right"));
                if !stage.labels("option").iter().any(|card| card == on) {
                    continue;
                }
                let [x, y, wide, _] = stage.rect(&stage.item(on));
                // What is seen of a card behind others is its upper edge.
                press(&mut stage, (x + wide * 0.4, y + 4.0), slip);
                let there = names.iter().all(|name| stage.is(name));
                assert!(there, "{on} with {} in front, by {slip:?}", names[front]);
                assert!(stage.app().over.dialog.is_none(), "and nothing is asked");
            }
        }
    }
}

/// Pictures of three days, by when they were changed.
fn three_days() -> Stage {
    let mut stage = Stage::new(&["a.jpg", "b.jpg", "c.jpg", "notes.txt", "d.jpg"]);
    for (name, day) in [("a.jpg", 3), ("b.jpg", 3), ("c.jpg", 5), ("d.jpg", 20)] {
        let at = maia_base::time::from_local(2024, 5, day, 12, 0, 0).unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(stage.path(name))
            .unwrap();
        file.set_modified(maia_base::time::from_seconds(at))
            .unwrap();
    }
    stage.run(Command::Refresh);
    stage.run(Command::ViewCalendar);
    stage.window.update(|app, _| app.calendar_ready(false));
    stage.rest();
    stage
}

#[test]
fn a_day_of_the_calendar_chooses_its_pictures() {
    let mut stage = three_days();
    assert!(stage.shows("May 2024"));
    assert!(stage.shows("4 pictures"));
    assert_eq!(stage.window.state.is_on(Command::ViewCalendar), Some(true));
    let day = |day: u32| {
        let date = maia_media::calendar::Date::new(2024, 5, day).unwrap();
        format!("day/{}", date.day())
    };
    stage.click(&day(3));
    assert_eq!(stage.chosen(), ["a.jpg", "b.jpg"]);
    stage.press("shift right");
    assert_eq!(stage.chosen(), ["a.jpg", "b.jpg"], "nothing on the fourth");
    stage.press("shift right");
    assert_eq!(stage.chosen(), ["a.jpg", "b.jpg", "c.jpg"]);
    stage.press("down");
    stage.press("down");
    stage.press("down");
    assert_eq!(stage.chosen(), ["d.jpg"], "not beyond the last");
    stage.press("pageup");
    assert!(stage.shows("April 2024"));
    stage.press("pagedown");
    stage.press("escape");
    assert_eq!(stage.window.state.is_on(Command::ViewCalendar), Some(false));
    assert_eq!(stage.chosen(), ["d.jpg"]);
}

/// The next command is about the day, and not about what was chosen before.
#[test]
fn a_day_without_pictures_lets_go_of_one_that_is_saved() {
    let mut stage = three_days();
    let file = stage.path("a.jpg");
    stage.app().tab_mut().choose_path(&file);
    let since = stage.app().tab().acts();
    let date = maia_media::calendar::Date::new(2024, 5, 3).unwrap();
    stage.click(&format!("day/{}", date.day()));
    stage.press("right");
    assert_eq!(stage.chosen(), [""; 0]);
    stage.app().tab_mut().stays_chosen(&file, since);
    assert_eq!(stage.chosen(), [""; 0]);
}

#[test]
fn without_pictures_there_is_no_calendar() {
    let mut stage = Stage::new(&["notes.txt"]);
    stage.run(Command::ViewCalendar);
    assert!(stage.shows("No pictures here"));
    assert!(stage.window.state.tab().page.is_none());
}

/// Two round corners on each other leave a rim of the lower one.
#[test]
fn what_dims_a_card_covers_its_corners_too() {
    let names: Vec<String> = (10..40).map(|n| format!("{n}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = Stage::new(&names);
    stage.run(Command::ViewStack);
    stage.rest();
    let card = stage.rect(&stage.item("30.txt"));
    let is_whole = |rect: [f32; 4]| rect.iter().zip(card).all(|(at, of)| (at - of).abs() < 0.01);
    let whole = stage
        .window
        .instances()
        .iter()
        .filter(|it| is_whole(it.rect));
    let dims: Vec<_> = whole
        .filter(|it| (0.3..0.99).contains(&it.fill[3]))
        .collect();
    assert_eq!(dims.len(), 1, "{card:?}");
    assert_eq!(dims[0].radii, [0.0; 4]);
}

#[test]
fn the_card_in_front_is_the_one_that_is_meant() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "c.txt", "folder/in.txt"]);
    stage.run(Command::ViewStack);
    let front = |stage: &Stage| {
        let tab = stage.window.state.tab();
        let id = tab.in_front().unwrap();
        tab.item(id).unwrap().text().into_owned()
    };
    assert_eq!(front(&stage), "folder");
    // Shift takes it along, and Escape leaves it where it is.
    stage.press("shift right");
    assert_eq!(stage.chosen(), ["folder", "a.txt"]);
    stage.press("escape");
    assert_eq!(stage.chosen(), Vec::<String>::new());
    assert_eq!(front(&stage), "a.txt");
    stage.press("right");
    assert_eq!(stage.chosen(), ["b.txt"]);
    stage.press("escape");
    stage.run(Command::Refresh);
    stage.rest();
    assert_eq!(front(&stage), "b.txt", "read again, it is still there");
    // What a filter finds first comes to the front, and stays there without it.
    stage.app().tab_mut().set_filter("c.txt");
    stage.rest();
    assert_eq!(front(&stage), "c.txt");
    stage.app().tab_mut().set_filter("");
    stage.rest();
    assert_eq!(front(&stage), "c.txt");
    stage.press("left");
    assert_eq!(stage.chosen(), ["b.txt"]);
    // Nothing chosen: Enter opens it, and nothing takes it away.
    stage.press("home");
    stage.press("escape");
    let away = [Command::Trash, Command::Cut, Command::Rename];
    assert!(!away.iter().any(|it| stage.app().can(*it)));
    stage.press("enter");
    stage.rest();
    assert!(stage.window.state.tab().path.ends_with("folder"));
}

#[test]
fn enter_opens_what_a_filter_found_after_escape() {
    let mut stage = Stage::new(&["a.txt", "b.txt", "folder/in.txt"]);
    stage.press("end");
    stage.press("escape");
    stage.app().tab_mut().set_filter("folder");
    stage.rest();
    stage.press("enter");
    stage.rest();
    assert!(stage.window.state.tab().path.ends_with("folder"));
}
