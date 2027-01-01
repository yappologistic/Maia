//! What is around the lists in the manner of Windows: each part starts the command it stands for,
//! for its own panel, and the parts are in one line. Maia's own look has none of it.

use maia_config::Command;
use maia_desktop::appearance::Scheme;

use super::Stage;
use super::command_bar::{WIDE, styled};
use crate::chrome;
use crate::git::demo;
use crate::list::Mode;
use crate::places::volumes::{On, Volume};
use crate::scenes::manner::{put_on, put_on_mac};

/// The keys of the elements on screen that have `part` in them.
fn keys(stage: &Stage, part: &str) -> Vec<String> {
    let elements = stage.window.elements();
    let keys = elements.iter().filter(|el| !el.exiting);
    let keys = keys.filter_map(|el| el.key.clone());
    keys.filter(|key| key.contains(part)).collect()
}

/// The upper edge, the height and the middle of what is called `key`.
fn line(stage: &Stage, key: &str) -> [f32; 2] {
    let [_, y, _, h] = stage.rect(key);
    [y + h / 2.0, h]
}

#[test]
fn maias_own_look_has_none_of_the_parts_of_the_style() {
    let own = Stage::sized(WIDE, &["a.txt"]);
    let windows = styled(WIDE, &["a.txt"]);
    for part in [
        "address/",
        "/refresh",
        "/foot/view_details",
        "/foot/view_large",
        "side-options",
    ] {
        assert!(keys(&own, part).is_empty(), "{part}");
        assert_eq!(keys(&windows, part).len(), 1, "{part}");
    }
}

#[test]
fn the_path_is_in_a_box_as_high_as_the_filter_that_takes_all_the_room() {
    let mut stage = styled(WIDE, &["folder/a.txt"]);
    let id = stage.app().panels.active();
    let address = format!("address/{id}");
    let filter = format!("filter/{id}/field");
    assert_eq!(line(&stage, &address), line(&stage, &filter));
    let up = stage.rect(&format!("{id}/refresh"));
    let [x, _, w, _] = stage.rect(&address);
    let [end, ..] = stage.rect(&filter);
    assert!((4.0..12.0).contains(&(x - up[0] - up[2])), "{x} {up:?}");
    assert!((4.0..12.0).contains(&(end - x - w)), "{x} {w} {end}");
    // Another folder has another path, and the box stays where it is.
    let before = stage.rect(&address);
    stage.go("folder");
    assert_eq!(stage.rect(&address), before);
    // Its empty end is where one types a path.
    stage.click(&format!("type-path/{id}"));
    assert!(stage.app().over.dialog.is_some());
}

#[test]
fn refresh_reads_the_folder_of_its_own_panel() {
    let mut stage = styled((1400.0, 700.0), &["l/one.txt", "r/two.txt"]);
    let left = stage.app().panels.active();
    stage.go("l");
    stage.run(Command::SplitRight);
    let right = stage.app().panels.active();
    stage.click(&format!("{left}/refresh"));
    assert_eq!(stage.app().panels.active(), left);
    let is_there = |stage: &mut Stage| stage.names().contains(&"new.txt".to_owned());
    std::fs::write(stage.path("l/new.txt"), "").unwrap();
    stage.click(&format!("{left}/refresh"));
    stage.comes_to("the new file is listed", is_there);
    assert_ne!(left, right);
}

#[test]
fn the_two_buttons_at_the_foot_say_and_change_how_their_own_list_is_shown() {
    let mut stage = styled((1400.0, 700.0), &["a.txt"]);
    let left = stage.app().panels.active();
    stage.run(Command::SplitRight);
    let right = stage.app().panels.active();
    let mode = |stage: &mut Stage, id| stage.app().panels.get(id).unwrap().tab().mode();
    let before = mode(&mut stage, right);
    stage.click(&format!("{left}/foot/view_large"));
    assert!(matches!(mode(&mut stage, left), Mode::Tiles(_)));
    assert_eq!(mode(&mut stage, right), before);
    stage.click(&format!("{left}/foot/view_details"));
    assert_eq!(mode(&mut stage, left), Mode::Details);
}

#[test]
fn a_panel_has_one_button_for_the_preview_with_the_command_bar_and_without() {
    for has_bar in [true, false] {
        let mut stage = styled(WIDE, &["a.txt"]);
        stage.app().settings.command_bar = has_bar;
        stage.rest();
        let id = stage.app().panels.active();
        let buttons = keys(&stage, "/toggle_inspector");
        assert_eq!(buttons, [format!("{id}/toggle_inspector")], "{has_bar}");
        stage.click(&buttons[0]);
        assert!(stage.app().panels.get(id).unwrap().inspector);
    }
}

#[test]
fn options_are_at_the_foot_of_the_sidebar_apart_from_what_scrolls() {
    let mut stage = styled(WIDE, &["a.txt"]);
    let [_, top, _, high] = stage.rect("side-list");
    let [_, row, _, _] = stage.rect("side-options");
    assert!(top + high <= row, "{top} {high} {row}");
    stage.click("side-options");
    assert!(stage.app().over.dialog.is_some());
    assert!(stage.shows("Options"));
}

#[test]
fn the_field_at_the_top_is_in_one_line_with_the_tabs() {
    let mut stage = styled(WIDE, &["a.txt", "folder/"]);
    stage.run(Command::NewTab);
    let tabs = keys(&stage, "tab/");
    let front = format!("tab/{}", stage.app().tab().id);
    let behind = tabs.iter().find(|key| **key != front).unwrap();
    let [middle, _] = line(&stage, behind);
    for key in ["search", "toggle-side"] {
        let [own, _] = line(&stage, key);
        assert!((own - middle).abs() < 0.6, "{key}: {own} {middle}");
    }
}

#[test]
fn a_line_is_above_options_only_while_rows_go_on_below_what_is_seen() {
    let is_there = |stage: &Stage| !keys(stage, "side-edge").is_empty();
    let names: Vec<String> = (0..20).map(|at| format!("{at}/")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let sized = |high: f32| {
        let mut stage = styled((1100.0, high), &names);
        let marks = names.iter().map(|name| stage.path(name)).collect();
        stage.app().saved.bookmarks = marks;
        stage.rest();
        stage
    };
    assert!(!is_there(&sized(1400.0)), "all is seen");
    let mut low = sized(500.0);
    assert!(is_there(&low));
    let [x, y, wide, thick] = low.rect("side-edge");
    let [_, top, room, tall] = low.rect("side-list");
    assert!((y - top - tall).abs() < 0.1 && thick <= 1.0, "{y} {thick}");
    assert!((room - wide - 16.0).abs() < 0.1, "{room} {wide}");
    // At the end of the list it goes, and it comes back.
    let (across, down) = (x + wide / 2.0, top + tall / 2.0);
    let turn = |stage: &mut Stage, by: f32| {
        // Only frames: that the line comes and goes has to be asked for by the list.
        stage.window.wheel(across, down, by);
        for _ in 0..30 {
            stage.window.frame(1.0 / 60.0);
        }
    };
    turn(&mut low, -4000.0);
    assert!(!is_there(&low), "the end is seen");
    turn(&mut low, 4000.0);
    assert!(is_there(&low));
    // It is right when the sidebar was away, too.
    low.run(Command::ToggleSidebar);
    low.run(Command::ToggleSidebar);
    assert!(is_there(&low));
}

/// What is said on the left of the foot of the panel in front, as far as it is seen: the words,
/// where they begin and how wide they are.
fn said(stage: &Stage) -> Vec<(String, [f32; 2])> {
    let id = stage.window.state.panels.active();
    let foot = stage.rect(&format!("foot/{id}"));
    let within = format!("said%2F{id}/");
    let elements = stage.window.elements();
    let texts = elements.iter().filter(|el| el.path.contains(&within));
    let texts = texts.filter_map(|el| Some((el.text.clone()?, el.rect)));
    let seen = texts.filter(|(_, [_, y, _, h])| y + h / 2.0 < foot[1] + foot[3]);
    seen.map(|(words, [x, _, w, _])| (words, [x, w])).collect()
}

/// The folder of a repository whose branch has so long a name that the words at the foot lose their
/// room in many widths, not in a few that depend on how wide the letters of a system are.
fn at_the_foot(is_windows: bool, has_jobs: bool) -> Stage {
    let stage = Stage::harbor(|root, tools| {
        demo::changed(root, tools)?;
        let rename = ["branch", "-m", "lamps-for-the-long-pier"];
        demo::git(tools, root, &rename, "").map(drop)
    });
    at_the_foot_of(stage, is_windows, has_jobs)
}

/// The same with the repository that `stage` shows.
fn at_the_foot_of(mut stage: Stage, is_windows: bool, has_jobs: bool) -> Stage {
    if is_windows {
        put_on(stage.app(), Scheme::Light, [0.0, 0.47, 0.83]);
    }
    if has_jobs {
        let folder = stage.path("harbor");
        stage
            .window
            .update(|app, _| crate::files::scenes::chip(app));
        stage.rest();
        stage.go(&folder.to_string_lossy());
    }
    // Whether folders are added up depends on the disk, and how long the words are on that.
    stage.app().settings.folder_sizes = false;
    stage.app().settings_changed();
    // What was asked for before that still comes.
    stage.rest();
    for inside in std::fs::read_dir(stage.path("harbor")).unwrap() {
        let inside = inside.unwrap().path();
        stage.app().engines.totals.forget(&inside);
    }
    stage.rest();
    stage.comes_to("the branch is there", |stage| {
        !keys(stage, "branch/").is_empty()
    });
    as_wide(&mut stage, 1500);
    assert!(stage.shows("123 GB free"));
    assert_eq!(!keys(&stage, "transfers").is_empty(), has_jobs);
    stage
}

/// Gives the window this width, on a drive that says how much is free.
fn as_wide(stage: &mut Stage, wide: u16) {
    as_wide_at(stage, wide, 1.0);
}

/// The same on a screen of this `scale`.
fn as_wide_at(stage: &mut Stage, wide: u16, scale: f32) {
    stage.window.set_viewport((f32::from(wide), 700.0), scale);
    stage.rest();
    let drive = Volume {
        name: "Disk".into(),
        path: stage.path(""),
        room: Some([500_000_000_000, 123_000_000_000]),
        system: "ext4".into(),
        on: On::Disk,
        drive: None,
    };
    // The next look at the places takes it away, whenever that comes.
    stage.soon("drawn with the drive", |stage| {
        let mut was_there = false;
        stage.window.update(|app, _| {
            let volumes = &mut app.sidebar.volumes;
            was_there = volumes.iter().any(|it| it.name == drive.name);
            *volumes = vec![drive.clone()];
        });
        was_there
    });
}

/// Whether nothing at the foot goes beyond its edge, by the `last` of what is there.
fn ends_within(stage: &Stage, last: &str) -> bool {
    let id = stage.window.state.panels.active();
    let [x, _, w, _] = stage.rect(&format!("foot/{id}"));
    keys(stage, last).iter().all(|last| {
        let [at, _, long, _] = stage.rect(last);
        at + long <= x + w
    })
}

/// Where the first words at the foot are.
fn first(stage: &Stage) -> [f32; 4] {
    let elements = stage.window.elements();
    let begins =
        |text: &Option<String>| text.as_ref().is_some_and(|it| it.starts_with("5 folders"));
    let words = elements.iter().find(|el| begins(&el.text));
    words.expect("they are there").rect
}

#[test]
fn a_long_branch_leaves_the_words_and_the_jobs_their_room() {
    for is_windows in [false, true] {
        let mut stage = at_the_foot(is_windows, true);
        let ahead = |stage: &Stage| {
            let elements = stage.window.elements();
            let count = elements
                .iter()
                .find(|el| el.text.as_deref() == Some("\u{2191}1"));
            count.map(|el| el.rect[2])
        };
        let whole = ahead(&stage).unwrap();
        for wide in (420..=1300).rev().step_by(20) {
            as_wide(&mut stage, wide);
            let words = first(&stage);
            assert!(words[2] > 24.0, "{is_windows} {wide}: {words:?}");
            assert!(ends_within(&stage, "transfers"), "{is_windows} {wide}");
            let is_whole = ahead(&stage).is_none_or(|it| it > whole - 0.6);
            assert!(is_whole, "{is_windows} {wide}: how many commits to push");
        }
    }
}

/// What is said on the branch at the foot, and where each of it is.
fn on_the_branch(stage: &Stage) -> Vec<(String, [f32; 4])> {
    let elements = stage.window.elements();
    let texts = elements.iter().filter(|el| el.path.contains("branch%2F"));
    texts
        .filter_map(|el| Some((el.text.clone()?, el.rect)))
        .collect()
}

#[test]
fn the_name_of_a_short_branch_is_whole_while_the_words_can_give_way() {
    for is_windows in [false, true] {
        let mut stage = at_the_foot_of(Stage::harbor(demo::changed), is_windows, false);
        let whole = on_the_branch(&stage);
        assert_eq!(whole[0].0, "main");
        let mut least = f32::MAX;
        for wide in (500..=1000).rev().step_by(10) {
            as_wide(&mut stage, wide);
            let now = on_the_branch(&stage);
            if now.is_empty() {
                break; // A panel that narrow has none.
            }
            let words = first(&stage)[2];
            least = least.min(words);
            // With a quarter of a point less it is cut on a fine screen.
            let is_whole = now[0].1[2] > whole[0].1[2] - 0.2;
            let has_given_way = words < 48.5;
            assert!(is_whole || has_given_way, "{is_windows} {wide}: {now:?}");
        }
        assert!(least < 120.0, "the words had room in all widths: {least}");
    }
}

#[test]
fn what_stopped_stays_on_the_branch_at_the_foot() {
    for (is_windows, has_jobs) in [(false, false), (false, true), (true, false), (true, true)] {
        let stage = Stage::harbor(|root, tools| {
            demo::changed(root, tools)?;
            let head = demo::git(tools, root, &["rev-parse", "HEAD"], "")?;
            std::fs::write(root.join(".git/CHERRY_PICK_HEAD"), head)
        });
        let mut stage = at_the_foot_of(stage, is_windows, has_jobs);
        assert_eq!(on_the_branch(&stage).len(), 3, "a name, a word and a count");
        let whole = on_the_branch(&stage)[1].1[2];
        let mut least = whole;
        for wide in (500..=1000).rev().step_by(10) {
            as_wide(&mut stage, wide);
            let Some(chip) = keys(&stage, "branch/").pop() else {
                break; // A panel that narrow has none.
            };
            let [x, _, w, _] = stage.rect(&chip);
            let now = on_the_branch(&stage);
            least = least.min(now[1].1[2]);
            for (said, [at, _, long, _]) in now {
                let is_in = at >= x && at + long <= x + w - 5.9;
                assert!(is_in, "{is_windows} {has_jobs} {wide}: {said}");
            }
        }
        assert!(least < whole, "it had room in all widths");
    }
}

/// So the sign that a folder is read stands beside them, and at the edge where there are none.
#[test]
fn few_words_at_the_foot_take_no_more_room_than_they_need() {
    let own = Stage::sized(WIDE, &[]);
    let elements = own.window.elements();
    let empty = elements
        .iter()
        .filter(|el| el.text.as_deref() == Some("Empty"));
    let empty = empty.map(|el| el.rect[2]).fold(0.0, f32::max);
    assert!(empty > 20.0 && empty < 44.0, "{empty}");
    let mut windows = styled(WIDE, &[]);
    let id = windows.app().panels.active();
    let [_, _, wide, _] = windows.rect(&format!("said/{id}"));
    assert!(wide > 20.0 && wide < 44.0, "{wide}");
}

/// Whether there is anything in it is not known.
#[test]
fn the_foot_does_not_call_a_folder_empty_that_is_not_there() {
    let mut stage = Stage::sized(WIDE, &["a.txt"]);
    let scenes = crate::scenes::ALL.iter();
    let (_, away) = scenes
        .copied()
        .find(|(name, _)| *name == "list-away")
        .unwrap();
    stage.window.update(|app, _| away(app));
    stage.rest();
    assert!(stage.shows("This folder is not there"));
    assert!(!stage.shows("Empty"));
}

#[test]
fn no_words_at_the_foot_are_cut_but_the_first() {
    for has_jobs in [false, true] {
        let mut stage = at_the_foot(true, has_jobs);
        let id = stage.app().panels.active();
        let whole = said(&stage);
        assert!(
            whole.len() == 3 && whole[1].0.ends_with(" in files"),
            "{whole:?}"
        );
        let mut fewest = whole.len();
        for wide in (420..=1300).rev().step_by(20) {
            as_wide(&mut stage, wide);
            let now = said(&stage);
            assert!(!now.is_empty(), "{wide}");
            fewest = fewest.min(now.len());
            for (at, (part, all)) in now.iter().zip(&whole).enumerate() {
                assert_eq!(part.0, all.0, "{wide}");
                let is_whole = part.1[1] > all.1[1] - 0.6;
                assert!(is_whole || at == 0 && now.len() == 1, "{wide}: {now:?}");
                assert!(part.1[1] > 24.0, "{wide}: nothing is left of {now:?}");
            }
            // Nor does anything else lie over them.
            let (_, [x, w]) = now.last().unwrap();
            if let [next] = &keys(&stage, "branch/")[..] {
                assert!(x + w <= stage.rect(next)[0], "{wide}: {now:?}");
            }
            let views = format!("{id}/foot/view_large");
            assert!(ends_within(&stage, &views), "{wide}: beyond the edge");
        }
        assert_eq!(fewest, 1, "a narrow window has no room for all");
    }
}

#[test]
fn nothing_beside_the_path_takes_the_room_that_it_needs() {
    // Refresh comes at some width of the first, and the filter at one of the second.
    for (has_bar, name, widths) in [
        (true, "ffffffffff", (790..850_u16).step_by(1)),
        (
            false,
            "a folder with a name as long as they are",
            (950..1150).step_by(5),
        ),
    ] {
        let mut stage = styled(WIDE, &[&format!("{name}/a.txt")]);
        stage.app().settings.command_bar = has_bar;
        stage.go(name);
        let id = stage.app().panels.active();
        let (mut with, mut without) = (0, 0);
        for wide in widths {
            stage.window.set_viewport((f32::from(wide), 600.0), 1.0);
            stage.rest();
            let has = |key: &str| !keys(&stage, key).is_empty();
            // Where the last folder is cut, there is no room to press after it.
            let is_whole = has(&format!("type-path/{id}"));
            let has_more = has(&format!("{id}/refresh")) || has(&chrome::filter_key(id));
            assert!(is_whole || !has_more, "{has_bar} {wide}");
            *(if has_more { &mut with } else { &mut without }) += 1;
        }
        assert!(with > 0 && without > 0, "{with} {without}");
    }
}

#[test]
fn the_shelf_stays_in_a_low_sidebar() {
    let files = ["1", "2", "3", "4", "5", "6"];
    let mut stage = styled(WIDE, &files);
    let all = files.map(|name| stage.path(name)).to_vec();
    stage.app().put_on_shelf(all);
    let (mut with, mut without) = (0, 0);
    for high in (320..700_u16).step_by(10) {
        stage.window.set_viewport((WIDE.0, f32::from(high)), 1.0);
        stage.rest();
        let [_, side, _, side_high] = stage.rect("side");
        let [_, shelf, _, shelf_high] = stage.rect("shelf");
        if keys(&stage, "side-options").is_empty() {
            without += 1;
            continue;
        }
        with += 1;
        assert!(shelf >= side, "{high}: {shelf} {side}");
        let [_, options, _, _] = stage.rect("side-options");
        assert!(shelf + shelf_high <= options && options < side + side_high);
    }
    assert!(with > 0 && without > 0, "{with} {without}");
}

/// Lines part the tabs that nothing else parts. One that was pointed at and then pressed is not
/// pointed at any more once the pointer has left.
#[test]
fn a_tab_that_the_pointer_left_is_not_pointed_at_when_it_was_pressed_before() {
    let mut stage = styled(WIDE, &["a.txt"]);
    for _ in 0..3 {
        stage.run(Command::NewTab);
    }
    let key = format!("tab/{}", stage.app().tab().id);
    stage.run(Command::PrevTab);
    stage.hover(&key, 0.1);
    let pointed = |stage: &mut Stage| stage.app().panels.now().pointed;
    assert!(pointed(&mut stage).is_some());
    stage.click(&key);
    stage.hover("side-options", 0.1);
    assert_eq!(pointed(&mut stage), None);
}

#[test]
fn the_foot_of_the_style_has_words_and_no_ring_of_colours() {
    let files = ["a.txt", "b.png", "c.mp3"];
    let ring = |stage: &Stage| !keys(stage, "kinds").is_empty();
    assert!(ring(&Stage::sized(WIDE, &files)));
    let mut stage = styled(WIDE, &files);
    assert!(!ring(&stage));
    // What it said is told by the words.
    let words = format!("said/{}", stage.app().panels.active());
    let elements = stage.window.elements();
    let told = elements.iter().find(|el| el.key.as_ref() == Some(&words));
    let help = told.and_then(|el| el.help.clone());
    assert!(help.is_some_and(|help| help.contains('%')));
}

/// What lies on something else at the foot in the style of macOS, or beyond its edge, or has lost
/// all its words.
fn amiss_at_the_mac_foot(stage: &Stage) -> Option<String> {
    let id = stage.window.state.panels.active();
    let foot = stage.rect(&format!("foot/{id}"));
    let parts = [
        format!("branch/{id}"),
        format!("changes/{id}"),
        format!("said/{id}"),
        "kinds".to_owned(),
        "transfers".to_owned(),
        format!("icon-size-{id}"),
    ];
    let there: Vec<(String, [f32; 4])> = parts
        .into_iter()
        .filter_map(|key| stage.finds(&key).map(|rect| (key, rect)))
        .filter(|(_, [_, y, ..])| *y >= foot[1])
        .collect();
    let mut end = foot[0];
    for (key, [x, _, wide, _]) in &there {
        if *x < end - 0.6 || x + wide > foot[0] + foot[2] + 0.6 {
            return Some(format!("{key}: {there:?} in {foot:?}"));
        }
        if key.starts_with("said") && *wide < 30.0 {
            return Some(format!("no words are left: {there:?}"));
        }
        end = x + wide;
    }
    // Nor does what is in a button go beyond it.
    let elements = stage.window.elements();
    let texts = elements.iter().filter(|el| el.text.is_some());
    let mut inside = texts.filter_map(|el| {
        let (_, button) = there.iter().find(|(key, _)| {
            let within = format!("{}/", key.replace('/', "%2F"));
            el.path.contains(&within)
        })?;
        let [x, _, wide, _] = el.rect;
        let is_in = x >= button[0] - 0.6 && x + wide <= button[0] + button[2] + 0.6;
        (!is_in).then(|| format!("{:?} at {:?} in {button:?}", el.text, el.rect))
    });
    inside.next()
}

#[test]
fn nothing_lies_on_something_else_at_the_foot_of_the_style_of_macos() {
    for (has_git, has_jobs) in [(true, false), (false, true), (true, true)] {
        let mut stage = at_the_foot(false, has_jobs);
        put_on_mac(stage.app(), Scheme::Light, false);
        if !has_git {
            std::fs::create_dir(stage.path("plain")).unwrap();
            std::fs::write(stage.path("plain/a.txt"), "words").unwrap();
            stage.go(&stage.path("plain").to_string_lossy());
        }
        for (view, scale) in [(Command::ViewLarge, 1.0), (Command::ViewDetails, 2.0)] {
            stage.run(view);
            for wide in (420..=1300).step_by(20) {
                as_wide_at(&mut stage, wide, scale);
                let foot = stage.rect(&format!("foot/{}", stage.window.state.panels.active()));
                let amiss = amiss_at_the_mac_foot(&stage);
                let case = format!("git {has_git}, jobs {has_jobs}, {view:?}, {wide}, {scale}");
                assert_eq!(amiss, None, "{case}, {foot:?}");
            }
            // All of it is there where it has room, and the words in the middle.
            assert_eq!(!keys(&stage, "branch/").is_empty(), has_git);
            assert_eq!(!keys(&stage, "transfers").is_empty(), has_jobs);
            assert_eq!(keys(&stage, "kinds").len(), 1);
        }
    }
}
