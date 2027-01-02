//! What moves in the style of macOS, and what does not. The times are those of films of macOS 26.

use maia_config::Command;
use maia_desktop::appearance::Scheme;
use rune::ElementInfo;

use super::{FRAME, LONG, Stage, moving, put_on_mac, smooth};

fn mac(files: &[&str]) -> Stage {
    put_on(smooth(files))
}

fn put_on(mut stage: Stage) -> Stage {
    put_on_mac(stage.app(), Scheme::Light, false);
    stage.rest();
    assert!(stage.app().look.is_mac() && stage.app().look.smooth);
    stage
}

/// The one element whose path has `part` in it and ends with `end`.
fn one(stage: &Stage, part: &str, end: &str) -> Option<ElementInfo> {
    let mut all = stage.window.elements().into_iter();
    all.find(|el| el.path.contains(part) && el.path.ends_with(end))
}

#[test]
fn what_is_chosen_and_what_a_folder_shows_are_there_at_once() {
    let mut stage = mac(&["one/a.txt", "two/b.txt"]);
    std::thread::sleep(std::time::Duration::from_millis(320));
    // A folder takes as long as the disk does, and meanwhile a ring turns.
    let glides = |stage: &mut Stage| {
        let mut moved = moving(stage, LONG);
        moved.retain(|path, steps| *steps > 2 && !path.ends_with("/spinner"));
        moved
    };
    stage.window.click(&stage.called("link", "Computer"));
    let moved = glides(&mut stage);
    assert!(moved.is_empty(), "{moved:?}");
    stage.rest();
    std::thread::sleep(std::time::Duration::from_millis(320));
    does(&mut stage, Command::Back);
    let moved = glides(&mut stage);
    assert!(moved.is_empty(), "{moved:?}");
}

/// Where the element at the end of whose path is `end` is in each of `frames` frames, and how strong.
fn film(stage: &mut Stage, end: &str, frames: usize) -> Vec<([f32; 4], f32)> {
    let shot = |stage: &mut Stage| {
        stage.window.frame(FRAME);
        let el = one(stage, "", end).unwrap_or_else(|| panic!("no {end}"));
        (el.rect, el.opacity)
    };
    (0..frames).map(|_| shot(stage)).collect()
}

/// The farthest that a side went from one frame to the next.
fn step(film: &[([f32; 4], f32)]) -> f32 {
    let steps = film.windows(2).flat_map(|two| {
        let [x, y, wide, high] = two[0].0;
        let [to_x, to_y, to_wide, to_high] = two[1].0;
        let sides = [to_x - x, to_y - y, to_x + to_wide - x - wide];
        sides.into_iter().chain([to_y + to_high - y - high])
    });
    steps.map(f32::abs).fold(0.0, f32::max)
}

/// Does `command` as a press does, in which what it changes may glide.
fn does(stage: &mut Stage, command: Command) {
    stage.window.update(|app, tx| {
        tx.animated();
        app.run(command, tx);
    });
}

#[test]
fn the_button_to_find_something_grows_to_its_field() {
    let mut stage = Stage::sized((720.0, 600.0), &["a.txt", "b.txt"]);
    stage.app().settings.style_animations = true;
    stage.app().keep_settings();
    let mut stage = put_on(stage);
    let before = one(&stage, "tools", "/search").unwrap().rect;
    does(&mut stage, Command::FocusFilter);
    let all = film(&mut stage, "/search", LONG);
    let end = all[LONG - 1].0;
    let right = |rect: [f32; 4]| rect[0] + rect[2];
    for (rect, _) in &all {
        assert!((right(*rect) - right(before)).abs() < 0.6, "{rect:?}");
        assert!(rect[2] <= end[2] + 0.02, "no larger than its end");
    }
    let grows = end[2] - before[2];
    assert!(
        grows > 50.0 && step(&all) < grows - 10.0,
        "{before:?} {all:?}"
    );
}

/// The sidebar goes, and the panel takes its room. What is at the end of the toolbar is not moved.
#[test]
fn the_end_of_the_toolbar_stays_where_it_is_when_the_sidebar_goes() {
    let mut stage = mac(&["a.txt", "b.txt"]);
    let before = one(&stage, "tools", "/search").unwrap().rect;
    for _ in 0..2 {
        stage.strike("ctrl b");
        for (rect, _) in film(&mut stage, "/search", LONG) {
            let apart = (rect[0] + rect[2] - before[0] - before[2]).abs();
            assert!(apart < 1.0, "{rect:?} was at {before:?}");
        }
        stage.rest();
    }
}

#[test]
fn tabs_make_room_for_a_new_one() {
    let mut stage = mac(&["a.txt"]);
    stage.strike("ctrl t");
    stage.rest();
    stage.strike("ctrl t");
    stage.window.frame(FRAME);
    let ids: Vec<u64> = stage
        .app()
        .panels
        .now()
        .tabs()
        .iter()
        .map(|tab| tab.id)
        .collect();
    let first = film(&mut stage, &format!("/#!tab%2F{}", ids[0]), LONG);
    assert!(step(&first) > 1.0, "it gives way");
    assert!(first.is_sorted_by(|one, next| one.0[2] + 0.01 >= next.0[2]));
    stage.rest();
    let all: Vec<[f32; 4]> = ids
        .iter()
        .map(|id| one(&stage, "", &format!("/#!tab%2F{id}")).unwrap().rect)
        .collect();
    assert!(
        all.windows(2)
            .all(|two| (two[0][0] + two[0][2] - two[1][0]).abs() < 0.6)
    );
    assert!(!stage.window.frame(FRAME), "at rest");
}

/// An alert grows as it comes. A sheet with parts of its own comes down and is never larger or
/// smaller than it is.
#[test]
fn a_sheet_comes_down_and_an_alert_grows() {
    let mut stage = mac(&["a.txt"]);
    let first = |stage: &mut Stage, role: &str| {
        // What is in folders is counted before it is asked.
        stage.soon(role, |stage| {
            let elements = stage.window.elements();
            elements.iter().any(|el| el.role == role)
        });
        let mut all = Vec::new();
        for _ in 0..LONG {
            let elements = stage.window.elements();
            let sheet = elements.iter().find(|el| el.role == role);
            let sheet = sheet.unwrap_or_else(|| panic!("no {role}"));
            all.push((sheet.scale, sheet.rect[1], sheet.opacity));
            stage.window.frame(FRAME);
        }
        all
    };
    stage.click(&stage.item("a.txt"));
    does(&mut stage, Command::BatchRename);
    let sheet = first(&mut stage, "dialog");
    assert!(
        sheet.iter().all(|(scale, ..)| (scale - 1.0).abs() < 1e-4),
        "{sheet:?}"
    );
    assert!(sheet[0].1 < sheet[LONG - 1].1 - 10.0, "{sheet:?}");
    let comes = |two: &[(f32, f32, f32)]| two[0].1 <= two[1].1 + 0.01 && two[0].2 <= two[1].2;
    assert!(sheet.windows(2).all(comes), "{sheet:?}");
    stage.press("escape");
    stage.pause();
    stage.click(&stage.item("a.txt"));
    does(&mut stage, Command::DeletePermanent);
    let alert = first(&mut stage, "alertdialog");
    assert!(alert[0].0 < 0.97, "{alert:?}");
    let most = alert.iter().map(|one| one.0).fold(0.0, f32::max);
    assert!((1.005..1.03).contains(&most), "{alert:?}");
    assert!((alert[LONG - 1].0 - 1.0).abs() < 1e-3, "{alert:?}");
}

/// Whatever is asked for, and however soon after the one before, all of it comes to rest.
#[test]
fn all_comes_to_rest_after_any_keys_at_any_time() {
    let mut stage = mac(&["one/a.txt", "two/b.txt", "c.txt"]);
    let keys: Vec<&str> = crate::tests::instant::KEYS.split(", ").collect();
    let mut dice = 0x9e37_79b9_u32;
    let mut roll = |below: usize| {
        dice ^= dice << 13;
        dice ^= dice >> 17;
        dice ^= dice << 5;
        dice as usize % below
    };
    for _ in 0..40 {
        let mut done = Vec::new();
        for _ in 0..=roll(5) {
            let (key, frames) = (keys[roll(keys.len())], roll(9));
            done.push((key, frames));
            stage.strike(key);
            for _ in 0..frames {
                // A frame may take long, as after a sleep of the computer.
                stage
                    .window
                    .frame(if roll(12) == 0 { 40_000.0 } else { FRAME });
            }
        }
        for el in stage.window.elements() {
            assert!(
                el.rect.iter().all(|side| side.is_finite()),
                "{done:?}: {el:?}"
            );
            assert!((0.0..=1.0).contains(&el.opacity), "{done:?}: {el:?}");
        }
        stage.hush();
        stage.pause();
        let moved = moving(&mut stage, 30);
        assert!(moved.is_empty(), "{moved:?} after {done:?}");
        // An answer that comes late may ask for a frame, but for no more than that.
        let drawn = (0..30).filter(|_| stage.window.frame(FRAME)).count();
        assert!(drawn < 3, "{drawn} frames after {done:?}");
    }
}
