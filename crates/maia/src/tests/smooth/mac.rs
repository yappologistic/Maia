//! What moves in the style of macOS, and what does not. The times are those of films of macOS 26.

use maia_config::Command;
use maia_desktop::appearance::Scheme;

use super::{FRAME, LONG, Stage, glides, moving, put_on_mac, smooth};

fn mac(files: &[&str]) -> Stage {
    put_on(smooth(files))
}

fn put_on(mut stage: Stage) -> Stage {
    put_on_mac(stage.app(), Scheme::Light, false);
    stage.rest();
    assert!(stage.app().look.is_mac() && stage.app().look.smooth);
    stage
}

#[test]
fn what_is_chosen_and_what_a_folder_shows_are_there_at_once() {
    let mut stage = mac(&["one/a.txt", "two/b.txt"]);
    std::thread::sleep(std::time::Duration::from_millis(320));
    stage.window.click(&stage.called("link", "Computer"));
    let moved = moving(&mut stage, LONG);
    assert!(moved.values().all(|steps| *steps <= 2), "{moved:?}");
    stage.rest();
    std::thread::sleep(std::time::Duration::from_millis(320));
    does(&mut stage, Command::Back);
    assert!(!glides(&mut stage, ""));
}

/// Does `command` as a press does, in which what it changes may glide.
fn does(stage: &mut Stage, command: Command) {
    stage.window.update(|app, tx| {
        tx.animated();
        app.run(command, tx);
    });
}

/// An alert grows as it comes. A sheet with parts of its own comes down and is never larger or
/// smaller than it is.
#[test]
fn a_sheet_comes_down_and_an_alert_grows() {
    let mut stage = mac(&["a.txt"]);
    let first = |stage: &mut Stage, role: &str| {
        let mut all = Vec::new();
        for _ in 0..LONG {
            stage.window.frame(FRAME);
            let elements = stage.window.elements();
            let sheet = elements.iter().find(|el| el.role == role);
            let sheet = sheet.unwrap_or_else(|| panic!("no {role}"));
            all.push((sheet.scale, sheet.rect[1], sheet.opacity));
        }
        all
    };
    does(&mut stage, Command::ConnectServer);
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
    // What is in folders is counted first.
    while stage.app().over.dialog.is_none() {
        std::thread::sleep(std::time::Duration::from_millis(1));
        stage.window.update(|app, _| _ = app.settle());
    }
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
        stage.pause();
        assert!(moving(&mut stage, 6).is_empty(), "{done:?}");
        assert!(!stage.window.frame(FRAME), "{done:?}");
    }
}
