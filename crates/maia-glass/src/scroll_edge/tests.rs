//! The veil under a bar is that of macOS 26.

use rune::render::{Instance, Kind};

use super::*;
use crate::cpu::Painter;
use crate::paint::{Placed, lay};
use crate::tests::{Picture, painted};

/// A bar over a list, as Rune hands it over: `high` points, at scale 2.
pub(crate) fn bar(ground: [u8; 3], side: Side, hard: bool, high: f32, top: f32) -> Placed {
    let ground = ground.map(|c| f32::from(c) / 255.0);
    let instance = Instance {
        rect: [0.0, top * 2.0, 80.0, high * 2.0],
        params: [Kind::Effect as u32 as f32, 0.0, 0.0, 2.0],
        uv: Slot::Edge { ground, side, hard }.packed(),
        ..Instance::end_layer()
    };
    Placed::of(&instance, [0.0; 2]).unwrap()
}

/// What is seen of content of one colour, in the middle of each row of a list 300 points high.
fn rows(placed: &Placed, content: u8) -> Vec<u8> {
    let list = Picture::new(80, 600, |_, _| [content; 3]);
    let mut all = list.pixels.clone();
    let glass = painted(&mut Painter::default(), placed.piece, list.at(placed.at));
    let [_, top] = placed.at;
    for (index, px) in glass.iter().enumerate() {
        let to = (top as usize * 80 + index) * 4;
        lay((&mut all[to..to + 4]).try_into().unwrap(), *px, 1.0);
    }
    (0..600).map(|y| all[(y * 80 + 40) * 4 + 1]).collect()
}

/// The rows of two pictures of macOS: a list of one colour below a bar of 52 points, read every
/// 3 points from the top, and above one of 32 points, read every 4 points from 250 points on.
#[test]
fn a_list_fades_under_a_bar_as_that_of_macos() {
    let black_light = [
        212, 213, 215, 215, 214, 212, 210, 205, 199, 191, 181, 168, 154, 137, 119, 101, 83, 66, 51,
        38, 28, 19,
    ];
    let white_dark = [
        68, 67, 66, 66, 67, 68, 70, 75, 80, 87, 96, 107, 119, 134, 150, 166, 182, 197, 210, 222,
        230, 238,
    ];
    let foot_light = [13, 23, 36, 53, 74, 98, 122, 146, 166, 183, 195, 203, 207];
    let foot_dark = [244, 235, 223, 208, 190, 169, 148, 126, 109, 94, 83, 76, 73];
    let cases: [(u8, u8, &[u8], Side); 4] = [
        (255, 0, &black_light, Side::Top),
        (30, 255, &white_dark, Side::Top),
        (255, 0, &foot_light, Side::Bottom),
        (30, 255, &foot_dark, Side::Bottom),
    ];
    for (ground, content, of_macos, side) in cases {
        let (bar, from, every) = match side {
            Side::Top => (bar([ground; 3], side, false, 52.0, 0.0), 0, 6),
            Side::Bottom => (bar([ground; 3], side, false, 32.0, 268.0), 500, 8),
        };
        let ours = rows(&bar, content);
        for (row, theirs) in (from..).step_by(every).zip(of_macos) {
            assert!(
                ours[row].abs_diff(*theirs) <= 4,
                "{content} under {ground} at row {row}: {} and not {theirs}",
                ours[row]
            );
        }
    }
}

/// A bar that ends at a line hides the same everywhere, and nothing beyond.
#[test]
fn a_hard_edge_ends_at_the_bar() {
    for (ground, content, of_macos) in [(255, 0, 230), (30, 255, 52), (30, 0, 27), (255, 128, 243)]
    {
        let ours = rows(&bar([ground; 3], Side::Top, true, 52.0, 0.0), content);
        assert!(
            ours[..104].iter().all(|c| c.abs_diff(of_macos) <= 1),
            "{ours:?}"
        );
        assert!(ours[104..].iter().all(|c| *c == content));
    }
}

/// macOS turns small glass dark where the ground is darker than 0.2 on average, and light where it
/// is brighter than 0.9. Under the glass of a toolbar, which is 36 points high in the middle of the
/// bar, no content brings the ground so far, so glass there need not turn.
#[test]
fn no_content_turns_the_glass_of_a_toolbar() {
    for (ground, content) in [(255, 0), (30, 255)] {
        let ours = rows(&bar([ground; 3], Side::Top, false, 52.0, 0.0), content);
        let under = &ours[16..88];
        let sum: f32 = under.iter().map(|c| f32::from(*c)).sum();
        let mean = sum / 255.0 / under.len() as f32;
        println!("{content} under {ground}: {mean:.3}");
        assert!(
            (0.25..0.85).contains(&mean),
            "{content} under {ground}: {mean}"
        );
    }
}
