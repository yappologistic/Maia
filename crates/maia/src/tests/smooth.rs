//! "Smooth animations": what opens, closes and changes place glides. Nobody waits for it, and once it
//! is over nothing is drawn.

use std::collections::HashMap;

use maia_config::Command;
use maia_desktop::appearance::Scheme;

use super::command_bar::{WIDE, styled};
use super::instant::gliding;
use super::{FRAME, Stage};
use crate::list::STOPS;
use crate::scenes::manner::put_on_mac;

mod mac;

/// Frames in which everything that moves has come to rest, and a few more.
const LONG: usize = 24;

fn smooth(files: &[&str]) -> Stage {
    let mut stage = Stage::new(files);
    let app = stage.app();
    assert!(
        !app.settings.smooth_animations,
        "it is off until it is chosen"
    );
    app.settings.smooth_animations = true;
    app.keep_settings();
    stage.rest();
    assert!(stage.app().look.smooth);
    stage
}

/// What differs from one frame to the next in `frames` frames, and in how many of them.
fn moving(stage: &mut Stage, frames: usize) -> HashMap<String, usize> {
    let mut last = HashMap::new();
    let mut steps = HashMap::new();
    for _ in 0..frames {
        stage.window.frame(FRAME);
        let all = stage.window.elements().into_iter();
        let all = all.filter(|el| !el.path.contains("/scroll-bar"));
        let now = all.map(|el| (el.path, (el.rect, el.effective_fill, el.opacity)));
        let now: HashMap<_, _> = now.collect();
        for (path, look) in &now {
            if last.get(path).is_some_and(|last| last != look) {
                *steps.entry(path.clone()).or_default() += 1;
            }
        }
        last = now;
    }
    steps
}

/// Whether something whose path has `part` in it glides now.
fn glides(stage: &mut Stage, part: &str) -> bool {
    let steps = moving(stage, LONG);
    steps
        .iter()
        .any(|(path, steps)| path.contains(part) && *steps > 2)
}

fn is_drawn(stage: &Stage, part: &str) -> bool {
    let all = stage.window.elements();
    all.iter().any(|el| el.path.contains(part))
}

/// Every program of Windows and macOS moves, so the window does in their manner. It asks for that in a
/// setting of its own: who turned it off there, or on elsewhere, said nothing of the others.
#[test]
fn in_the_manner_of_a_system_things_glide_until_somebody_turns_it_off() {
    let mut stage = styled(WIDE, &["a.txt"]);
    assert!(!stage.app().settings.smooth_animations);
    assert!(stage.app().look.is_windows() && stage.app().look.smooth);
    stage.run(Command::ToggleSmooth);
    assert!(!stage.app().look.smooth && !stage.app().settings.style_animations);
    assert!(!stage.app().settings.smooth_animations);
    stage.run(Command::ToggleSmooth);
    assert!(stage.app().look.smooth);
    stage.window.set_system_reduced_motion(true);
    stage.pause();
    assert!(!stage.app().look.smooth, "the system has the last word");
}

#[test]
fn what_opens_closes_and_goes_elsewhere_glides() {
    let mut stage = smooth(&["one/a.txt", "one/b.txt", "two/c.txt"]);
    let parts = [
        ("ctrl b", "side"),
        ("ctrl b", "side"),
        ("ctrl b", "panel%2F"),
        ("ctrl b", "panel%2F"),
        ("apart `", "terminal"),
        ("apart `", "terminal"),
        ("ctrl ,", "scrim"),
        ("escape", "scrim"),
    ];
    for (key, part) in parts {
        stage.strike(key);
        assert!(glides(&mut stage, part), "{part} after {key}");
        stage.rest();
    }
    std::thread::sleep(std::time::Duration::from_millis(320));
    let (from, to) = (stage.item("one"), "body%2F");
    stage.window.click(&from);
    stage.strike("enter");
    assert!(glides(&mut stage, to), "the list of a folder");
}

#[test]
fn nothing_goes_on_for_long_and_then_nothing_is_drawn() {
    let names: Vec<String> = (10..99).map(|n| format!("{n}/a.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut stage = smooth(&names);
    for key in super::instant::KEYS.split(", ") {
        stage.strike(key);
        let frames = (0..=2 * LONG).take_while(|_| {
            // A folder takes as long as the disk does, and meanwhile a ring turns.
            stage.window.update(|app, _| _ = app.settle());
            stage.window.frame(FRAME)
        });
        let frames = frames.count();
        assert!(frames <= 2 * LONG, "it goes on for long after {key}");
        stage.rest();
        stage.window.frame(FRAME);
        assert!(!stage.window.frame(FRAME), "at rest after {key}");
        assert!(moving(&mut stage, 6).is_empty(), "after {key}");
    }
}

#[test]
fn a_menu_that_closes_is_in_nobodys_way() {
    let mut stage = smooth(&["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"]);
    let at = stage.at(&stage.item("d.txt"));
    let first = stage.at(&stage.item("a.txt"));
    stage.window.pointer_move(first.0, first.1);
    stage.window.secondary_down(first.0, first.1);
    stage.window.secondary_up(first.0, first.1);
    // Its first line answers in the very first frame.
    stage.window.frame(FRAME);
    assert!(stage.app().over.popup.is_some());
    stage.strike("escape");
    stage.window.frame(FRAME);
    assert!(is_drawn(&stage, "popup"), "it is still seen");
    // The keyboard and the pointer are for what lies under it.
    stage.strike("end");
    stage.window.frame(FRAME);
    assert_eq!(stage.chosen(), ["e.txt"]);
    stage.window.pointer_move(at.0, at.1);
    stage.window.pointer_down(at.0, at.1);
    stage.window.pointer_up(at.0, at.1);
    stage.window.frame(FRAME);
    assert_eq!(stage.chosen(), ["d.txt"]);
    stage.rest();
    assert!(!is_drawn(&stage, "popup"));
}

#[test]
fn a_dialog_that_closes_is_in_nobodys_way() {
    let mut stage = smooth(&["a.txt", "b.txt", "c.txt"]);
    let at = stage.at(&stage.item("c.txt"));
    stage.run(Command::Options);
    stage.rest();
    stage.strike("escape");
    stage.window.frame(FRAME);
    assert!(stage.app().over.dialog.is_none());
    assert!(is_drawn(&stage, "scrim"), "it is still seen");
    stage.window.pointer_move(at.0, at.1);
    stage.window.pointer_down(at.0, at.1);
    stage.window.pointer_up(at.0, at.1);
    stage.window.frame(FRAME);
    assert_eq!(stage.chosen(), ["c.txt"]);
}

#[test]
fn what_is_in_a_dialog_changes_at_once() {
    let mut stage = smooth(&["a.txt"]);
    stage.run(Command::Options);
    stage.rest();
    stage.window.click(&stage.called("tab", "Preview"));
    stage.window.frame(FRAME);
    let all = stage.window.elements();
    let old: Vec<_> = all.iter().filter(|el| el.exiting).collect();
    assert!(old.is_empty(), "{:?}", old.first().map(|el| &el.path));
}

#[test]
fn a_folder_can_be_read_from_its_first_frame() {
    let mut stage = smooth(&["one/inside.txt", "two/b.txt"]);
    std::thread::sleep(std::time::Duration::from_millis(320));
    stage.select(&["one"]);
    stage.window.frame(FRAME);
    stage.strike("enter");
    // How strong the name is in the first frame that has it.
    let first = (0..400).find_map(|_| {
        stage.window.frame(FRAME);
        std::thread::sleep(std::time::Duration::from_millis(5));
        let all = stage.window.elements();
        let name = all
            .iter()
            .find(|el| el.text.as_deref() == Some("inside.txt"));
        name.map(|name| name.opacity)
    });
    assert!(first.is_some_and(|strong| strong > 0.3), "{first:?}");
}

#[test]
fn nothing_glides_when_the_system_asks_for_less_movement() {
    let mut stage = smooth(&["one/a.txt", "two/b.txt"]);
    stage.window.set_system_reduced_motion(true);
    stage.pause();
    assert!(!stage.app().look.smooth);
    for key in ["ctrl b", "ctrl b", "ctrl t", "ctrl w", "f1", "escape"] {
        stage.strike(key);
        assert_eq!(gliding(&mut stage), [""; 0], "after {key}");
        stage.rest();
    }
    stage.window.set_system_reduced_motion(false);
    stage.pause();
    assert!(stage.app().look.smooth);
    // The same with all movement off.
    stage.run(Command::ToggleAnimations);
    assert!(!stage.app().look.smooth && stage.app().settings.smooth_animations);
    // Whoever asks for it by name gets it.
    stage.run(Command::ToggleSmooth);
    assert!(stage.app().look.smooth && stage.app().settings.animations);
}

/// How strong the outermost that has `part` in its path is in each of `frames` frames while it is drawn.
fn fading(stage: &mut Stage, part: &str, frames: usize) -> Vec<f32> {
    let of = |stage: &mut Stage| {
        stage.window.frame(FRAME);
        let all = stage.window.elements();
        let parts = all.iter().filter(|el| el.path.contains(part));
        let el = parts.min_by_key(|el| el.path.len());
        el.map(|el| el.opacity)
    };
    (0..frames).map_while(|_| of(stage)).collect()
}

#[test]
fn a_menu_of_macos_is_there_at_once_and_fades_when_it_goes() {
    let mut stage = smooth(&["a.txt"]);
    put_on_mac(stage.app(), Scheme::Light, false);
    stage.rest();
    assert!(stage.app().look.is_mac() && stage.app().look.smooth);
    let at = stage.at(&stage.item("a.txt"));
    stage.window.pointer_move(at.0, at.1);
    stage.window.secondary_down(at.0, at.1);
    stage.window.secondary_up(at.0, at.1);
    let comes = fading(&mut stage, "popup", LONG);
    assert!(
        comes.len() == LONG && comes.iter().all(|it| *it >= 1.0),
        "{comes:?}"
    );
    stage.strike("escape");
    let goes = fading(&mut stage, "popup", LONG);
    assert!((6..LONG).contains(&goes.len()), "{goes:?}");
    assert!(goes.is_sorted_by(|one, next| one >= next), "{goes:?}");
}

#[test]
fn nothing_of_the_macos_style_glides_when_the_system_asks_for_less_movement() {
    let mut stage = smooth(&["one/a.txt", "two/b.txt"]);
    put_on_mac(stage.app(), Scheme::Dark, false);
    stage.rest();
    stage.window.set_system_reduced_motion(true);
    stage.pause();
    assert!(stage.app().look.is_mac() && !stage.app().look.smooth);
    for key in [
        "ctrl b", "ctrl b", "ctrl t", "ctrl w", "f1", "escape", "ctrl ,", "escape",
    ] {
        stage.strike(key);
        assert_eq!(gliding(&mut stage), [""; 0], "after {key}");
        stage.rest();
    }
}

#[test]
fn another_way_of_showing_a_list_comes_from_below() {
    let mut stage = smooth(&["a.txt", "b.txt"]);
    // It would be at rest at once so soon after its folder came.
    std::thread::sleep(std::time::Duration::from_millis(320));
    let was = stage.app().tab().mode().is_rows();
    let other = if was { STOPS.len() - 1 } else { 0 };
    stage.window.update(|app, _| app.set_zoom(STOPS[other]));
    assert_ne!(stage.app().tab().mode().is_rows(), was);
    assert!(glides(&mut stage, "body%2F"));
}

/// Whoever thinks better of it half way sees the thing turn round where it is. It does not begin
/// again, nor is it at once where it was going to.
#[test]
fn what_is_called_back_half_way_turns_round_where_it_is() {
    let mut stage = smooth(&["one/a.txt", "two/b.txt"]);
    // The left edge of the panel, which the sidebar makes room for.
    let edge = |stage: &Stage| {
        let all = stage.window.elements();
        let panel = all.iter().find(|el| {
            let key = el.key.as_deref();
            key.is_some_and(|key| key.starts_with("panel/"))
        });
        panel.map(|panel| panel.rect[0]).unwrap()
    };
    let glide = |stage: &mut Stage, frames: usize| {
        let mut places = vec![edge(stage)];
        for _ in 0..frames {
            stage.window.frame(FRAME);
            places.push(edge(stage));
        }
        places
    };
    let longest = |places: &[f32]| {
        let steps = places.windows(2).map(|two| (two[0] - two[1]).abs());
        steps.fold(0.0, f32::max)
    };
    let open = edge(&stage);
    stage.strike("ctrl b");
    let whole = glide(&mut stage, LONG);
    let closed = edge(&stage);
    assert!(open - closed > 100.0, "{open} {closed}");
    stage.strike("ctrl b");
    glide(&mut stage, LONG);
    assert!((edge(&stage) - open).abs() < 0.01);
    for turns_at in 1..12 {
        stage.strike("ctrl b");
        let there = glide(&mut stage, turns_at);
        stage.strike("ctrl b");
        let back = glide(&mut stage, LONG);
        for places in [&there, &back] {
            let step = longest(places);
            assert!(step <= longest(&whole) + 0.5, "{turns_at}: {step} at once");
        }
        let turned = back.iter().fold(open, |least, at| at.min(least));
        assert!(turned >= closed - 0.01, "{turns_at}: beyond its end");
        assert!((edge(&stage) - open).abs() < 0.01, "{turns_at}: {back:?}");
        assert!(
            moving(&mut stage, 4).is_empty(),
            "{turns_at}: it is at rest"
        );
    }
}

/// In how many frames the element at the end of whose path is `end`, with `part` in it, was in
/// another place than in the one before.
fn steps_of(stage: &mut Stage, part: &str, end: &str) -> usize {
    let mut places = Vec::new();
    for _ in 0..LONG {
        stage.window.frame(FRAME);
        let all = stage.window.elements();
        let is_it = |path: &str| path.contains(part) && path.ends_with(end);
        let mut found = all.iter().filter(|el| is_it(&el.path));
        places.extend(found.next().map(|el| el.rect));
        assert!(found.next().is_none(), "there is one {end} only");
    }
    let went = |two: &&[[f32; 4]]| (0..4).any(|at| (two[0][at] - two[1][at]).abs() > 0.01);
    places.windows(2).filter(went).count()
}

#[test]
fn a_mark_and_a_knob_go_to_their_other_place() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.app().settings.smooth_animations = true;
    stage.app().keep_settings();
    stage.click(&stage.called("link", "Computer"));
    stage.window.click(&stage.called("link", "Home"));
    assert!(steps_of(&mut stage, "", "/mark") > 2, "in the sidebar");
    stage.run(Command::Options);
    stage.rest();
    stage.window.click(&stage.called("tab", "Preview"));
    assert!(steps_of(&mut stage, "options", "/mark") > 2, "in the rail");
    stage.click(&stage.called("tab", "Appearance"));
    let switch = stage.called("switch", "Command bar");
    stage.window.click(&switch);
    assert!(steps_of(&mut stage, &switch, "/knob") > 2, "in a switch");
}
