//! What moves in the manner of Windows moves as it does there. The numbers that are held against are from
//! films of its own controls, which a program made for it showed on Windows 11.

use maia_config::Command;
use maia_testkit::cases;
use rune::ElementInfo;

use super::command_bar::{WIDE, styled};
use super::instant::gliding;
use super::smooth::{LONG, moving};
use super::{FRAME, Stage};

/// What `see` sees in each of so many frames.
fn film<T>(stage: &mut Stage, frames: usize, see: impl Fn(&[ElementInfo]) -> T) -> Vec<T> {
    let mut all = Vec::new();
    for _ in 0..frames {
        stage.window.frame(FRAME);
        all.push(see(&stage.window.elements()));
    }
    all
}

/// The frame that is drawn `seconds` after something began.
fn at(seconds: f64) -> usize {
    (seconds / FRAME).round() as usize - 1
}

/// The bars that are seen in what lies on top: the row each is in, its upper and its lower end.
fn bars(all: &[ElementInfo]) -> Vec<(String, f32, f32)> {
    let of_options = |el: &ElementInfo| el.path.contains("options%2Fpart");
    let over = all.iter().any(of_options);
    let is_bar = |el: &&ElementInfo| {
        el.path.ends_with("/mark") && el.opacity > 0.01 && of_options(el) == over
    };
    let bar = |mark: &ElementInfo| {
        let row = mark.path.trim_end_matches("/mark").to_owned();
        let strips = all.iter().filter(|el| {
            el.path.starts_with(&mark.path) && el.effective_fill.is_some() && el.rect[3] > 1000.0
        });
        let [upper, lower] = strips.collect::<Vec<_>>()[..] else {
            panic!("two strips are one bar: {}", mark.path)
        };
        (row, upper.rect[1], lower.rect[1] + lower.rect[3])
    };
    all.iter().filter(is_bar).map(bar).collect()
}

/// Follows the bar on its way from `from` to `to`, which was asked for just now: it reaches out of its row, and
/// then the one in the other row draws in what is behind it. There is never more than one.
fn watch_the_bar(stage: &mut Stage, from: &str, to: &str) {
    let down = stage.at(to).1 > stage.at(from).1;
    let [before] = &bars(&stage.window.elements())[..] else {
        panic!("there is one bar")
    };
    let before = before.clone();
    stage.window.click(to);
    let frames = film(stage, 45, bars);
    for (at, frame) in frames.iter().enumerate() {
        let [(row, top, foot)] = &frame[..] else {
            panic!("one bar in frame {at}: {frame:?}")
        };
        let is_first = (at + 1) as f64 * FRAME < 0.2;
        assert_eq!(row.contains(from), is_first, "in frame {at}");
        assert_eq!(row.contains(to), !is_first, "in frame {at}");
        // The end away from the other row stays where it is.
        let (_, was, ends) = if is_first { &before } else { &frames[44][0] };
        let (still, goes) = if down == is_first {
            (top - was, foot - ends)
        } else {
            (foot - ends, top - was)
        };
        assert!(still.abs() < 0.01, "frame {at}: {still}");
        let out = if down == is_first { goes } else { -goes };
        assert!(out > -0.01, "frame {at}: {out}");
    }
    let longest = frames.iter().map(|frame| frame[0].2 - frame[0].1);
    assert!(
        longest.fold(0.0, f32::max) > 40.0,
        "it reaches out of its row"
    );
    // The folder that was gone to takes as long as the disk does.
    stage.rest();
    assert!(moving(stage, 6).is_empty());
}

#[test]
fn the_bar_at_the_chosen_place_reaches_out_to_the_next_one() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.click(&stage.called("link", "Computer"));
    for (from, to) in [("Computer", "Home"), ("Home", "Computer")] {
        let (from, to) = (stage.called("link", from), stage.called("link", to));
        watch_the_bar(&mut stage, &from, &to);
    }
}

#[test]
fn the_bar_in_a_rail_reaches_out_to_the_next_part() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.run(Command::Options);
    stage.rest();
    for (from, to) in [("Appearance", "Preview"), ("Preview", "Appearance")] {
        let (from, to) = (stage.called("tab", from), stage.called("tab", to));
        stage.click(&from);
        watch_the_bar(&mut stage, &from, &to);
    }
}

/// How far the knob of a switch has come after so many seconds, as a share of its way, in the films.
const KNOB: [(f64, f32); 4] = [(0.05, 0.67), (0.113, 0.9), (0.176, 0.96), (0.223, 0.99)];

#[test]
fn the_knob_of_a_switch_goes_as_fast_as_in_windows() {
    let mut stage = styled(WIDE, &["a.txt"]);
    stage.run(Command::Options);
    stage.rest();
    stage.click(&stage.called("tab", "Appearance"));
    let switch = stage.called("switch", "Command bar");
    let knob = |all: &[ElementInfo]| {
        let mut knobs = all
            .iter()
            .filter(|el| el.path.contains(&switch) && el.path.ends_with("/knob"));
        knobs.next().map(|knob| knob.rect[0]).expect("it is drawn")
    };
    let start = knob(&stage.window.elements());
    stage.window.click(&switch);
    let way = film(&mut stage, 30, knob);
    let end = way[29];
    assert!((end - start).abs() > 15.0);
    for (time, there) in KNOB {
        // What a film shows is up to a frame old.
        let [older, newer] = [1, 0].map(|old| (way[at(time) - old] - start) / (end - start));
        let could_be = older - 0.03..newer + 0.03;
        assert!(could_be.contains(&there), "after {time} s: {could_be:?}");
    }
}

/// Opens the menu of the file `name`, without waiting for anything.
fn open_menu(stage: &mut Stage, name: &str) {
    let at = stage.at(&stage.item(name));
    stage.window.pointer_move(at.0, at.1);
    stage.window.secondary_down(at.0, at.1);
    stage.window.secondary_up(at.0, at.1);
}

/// The menu, or the dialog, in a frame: its rectangle and how strong it is.
fn floating(part: &str) -> impl Fn(&[ElementInfo]) -> Option<([f32; 4], f32)> {
    let part = part.to_owned();
    move |all| {
        let it = all.iter().find(|el| {
            el.key.as_deref().is_some_and(|key| {
                key.starts_with(&part) && (key.ends_with("/0") || key.ends_with("/panel"))
            })
        });
        it.map(|it| (it.rect, it.opacity))
    }
}

/// What in the menus that `open` opens is not as strong in the first frame as it is in the end.
fn pale(stage: &mut Stage, open: impl FnOnce(&mut Stage)) -> Vec<String> {
    stage.strike("escape");
    stage.rest();
    open(stage);
    let strong = |all: &[ElementInfo]| {
        // The point that it hangs on has nothing to see.
        let of_menu = all.iter().filter(|el| {
            el.path.contains("/#!menu%2F")
                && el.key.as_deref().is_none_or(|key| !key.ends_with("/at"))
        });
        let all = of_menu.map(|el| (el.path.clone(), el.opacity));
        all.collect::<std::collections::HashMap<_, _>>()
    };
    let frames = film(stage, LONG, strong);
    let (first, last) = (&frames[1], &frames[LONG - 1]);
    let pale = first
        .iter()
        .filter(|(path, is)| last.get(*path) != Some(is));
    pale.map(|(path, _)| path.clone()).collect()
}

/// A menu slides out from under its upper edge, of which half is seen at once, and only fades when it goes.
#[test]
fn a_menu_slides_out_and_fades_away() {
    let mut stage = styled(WIDE, &["a.txt"]);
    open_menu(&mut stage, "a.txt");
    let comes: Vec<_> = film(&mut stage, LONG, floating("menu/"))
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(comes.len(), LONG, "it is there from the first frame on");
    assert!(
        comes.iter().all(|(_, opacity)| *opacity >= 1.0),
        "{comes:?}"
    );
    let (last, _) = comes[LONG - 1];
    let pale = pale(&mut stage, |stage| open_menu(stage, "a.txt"));
    assert_eq!(pale, [""; 0]);
    let hidden: Vec<f32> = comes
        .iter()
        .map(|(it, _)| (last[1] - it[1]) / last[3])
        .collect();
    assert!((0.1..=0.5).contains(&hidden[0]), "{hidden:?}");
    assert!(hidden.is_sorted_by(|one, next| one >= next), "{hidden:?}");
    assert!(hidden[at(0.25)] < 0.001, "{hidden:?}");
    stage.strike("escape");
    let goes: Vec<_> = film(&mut stage, LONG, floating("menu/"))
        .into_iter()
        .flatten()
        .collect();
    assert!((3..=6).contains(&goes.len()), "{goes:?}");
    let stays = |it: &[f32; 4]| {
        it.iter()
            .zip(last)
            .all(|(one, other)| (one - other).abs() < 0.01)
    };
    assert!(goes.iter().all(|(it, _)| stays(it)), "{goes:?}");
}

/// A tooltip fades in, and without smooth animations it is there at once.
#[test]
fn a_tooltip_fades_in() {
    for smooth in [true, false] {
        let mut stage = styled(WIDE, &["a.txt"]);
        stage.app().settings.style_animations = smooth;
        stage.app().keep_settings();
        stage.rest();
        let (x, y) = stage.at("search");
        let command = format!("{}/bar/copy", stage.app().panels.active());
        stage.window.pointer_move(x, y);
        stage.rest();
        let (x, y) = stage.at(&command);
        stage.window.pointer_move(x, y);
        let drawn = |stage: &Stage| {
            let all = stage.window.instances().iter();
            all.map(|it| (it.rect, it.fill)).collect::<Vec<_>>()
        };
        // The ground of the button has its own way to change, which is over long before the text comes.
        for _ in 0..at(0.2) {
            stage.window.frame(FRAME);
        }
        let mut looks = vec![drawn(&stage)];
        for _ in 0..at(1.5) {
            stage.window.frame(FRAME);
            looks.push(drawn(&stage));
        }
        looks.dedup();
        assert!(looks.len() > 1, "there is one");
        assert_eq!(looks.len() > 4, smooth, "{} looks", looks.len());
    }
}

/// Whatever is done in whatever order, and however soon after each other: it comes to an end within a
/// second, and then no frame is drawn.
#[test]
fn whatever_is_done_comes_to_rest_and_then_nothing_is_drawn() {
    cases(12, |dice| {
        let mut stage = styled(WIDE, &["one/a.txt", "two/b.txt", "c.txt"]);
        for _ in 0..8 {
            act(&mut stage, dice.below(ACTS));
            for _ in 0..dice.below(20) {
                stage.window.frame(FRAME);
            }
        }
        stage.hush();
        stage.rest();
        for _ in 0..60 {
            stage.window.frame(FRAME);
        }
        assert!(!stage.window.frame(FRAME), "nothing is drawn at rest");
        assert!(moving(&mut stage, 4).is_empty());
    });
}

const ACTS: usize = 9;

fn act(stage: &mut Stage, which: usize) {
    match which {
        0 => stage.strike("ctrl b"),
        1 => stage.strike("escape"),
        2 => stage.strike("ctrl ,"),
        3 => stage.strike("ctrl t"),
        4 => stage.strike("ctrl w"),
        5 => stage.strike("f1"),
        6 => stage.strike("shift f10"),
        7 => stage.strike("down"),
        _ => stage.strike("ctrl shift p"),
    }
}

/// Who turned animations off in Windows sees none.
#[test]
fn nothing_moves_when_the_system_asks_for_less_movement() {
    let mut stage = styled(WIDE, &["one/a.txt", "two/b.txt", "c.txt"]);
    stage.window.set_system_reduced_motion(true);
    stage.pause();
    assert!(!stage.app().look.smooth);
    for which in [0, 0, 2, 1, 3, 4, 5, 1, 6, 1, 8, 1] {
        act(&mut stage, which);
        assert_eq!(gliding(&mut stage), [""; 0], "after {which}");
        stage.rest();
    }
    for place in ["Computer", "Home"] {
        stage.window.click(&stage.called("link", place));
        assert_eq!(gliding(&mut stage), [""; 0], "on the way to {place}");
        stage.rest();
    }
}
