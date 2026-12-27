use std::time::{Duration, Instant};

use maia_base::Wake;

use super::frames::Frames;
use super::*;
use crate::testing::{Folder, sample};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];

/// A frame of a GIF: its corner and size, its pixels by their number in the palette, its delay
/// in hundredths and what becomes of it.
type Drawn<'a> = ([u16; 2], [u16; 2], &'a [u8], u16, u8);

/// A GIF with a palette of clear, red, green and blue. Its pixels are not compressed: every
/// code is a pixel, and a clearing code comes often enough that codes stay three bits wide.
fn gif(size: [u16; 2], repeat: Option<u16>, frames: &[Drawn<'_>]) -> Vec<u8> {
    let pair = |[a, b]: [u16; 2]| [a.to_le_bytes(), b.to_le_bytes()].concat();
    let mut out = [b"GIF89a".to_vec(), pair(size), vec![0x91, 0, 0]].concat();
    out.extend([0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    if let Some(repeat) = repeat {
        out.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01");
        out.extend(repeat.to_le_bytes());
        out.push(0);
    }
    for (corner, size, pixels, delay, after) in frames {
        out.extend([0x21, 0xf9, 4, after << 2 | 1]);
        out.extend(delay.to_le_bytes());
        out.extend([0, 0, 0x2c]);
        out.extend([pair(*corner), pair(*size), vec![0, 2]].concat());
        let mut codes = vec![];
        for pair in pixels.chunks(2) {
            codes.push(4);
            codes.extend(pair);
        }
        codes.push(5);
        let bits: Vec<u8> = codes
            .iter()
            .flat_map(|code| (0..3).map(move |bit| code >> bit & 1))
            .collect();
        let byte = |bits: &[u8]| bits.iter().rev().fold(0, |byte, bit| byte << 1 | bit);
        let data: Vec<u8> = bits.chunks(8).map(byte).collect();
        for block in data.chunks(255) {
            out.push(block.len() as u8);
            out.extend(block);
        }
        out.push(0);
    }
    out.push(0x3b);
    out
}

/// One of `count` frames after the other, each of one of three colours.
fn run(side: u16, count: u8, repeat: Option<u16>) -> Vec<u8> {
    let area = usize::from(side) * usize::from(side);
    let pixels: Vec<Vec<u8>> = (0..count)
        .map(|number| vec![number % 3 + 1; area])
        .collect();
    let frames: Vec<Drawn<'_>> = pixels
        .iter()
        .map(|pixels| ([0, 0], [side, side], &pixels[..], 5, 1))
        .collect();
    gif([side, side], repeat, &frames)
}

#[test]
fn a_gif_puts_its_frames_over_each_other() {
    let bytes = gif(
        [8, 6],
        Some(2),
        &[
            ([0, 0], [8, 6], &[1; 48], 5, 1),
            ([2, 2], [4, 3], &[2; 12], 0, 2),
            ([0, 0], [2, 2], &[3, 3, 3, 0], 1, 3),
            ([7, 5], [1, 1], &[2], 30, 1),
        ],
    );
    let mut frames = Frames::open(&bytes).unwrap();
    let mut next = || {
        let delay = frames.advance();
        delay.map(|delay| (delay, frames.shown(100).unwrap()))
    };
    let (first, picture) = next().unwrap();
    assert_eq!(picture.at(0, 0), RED);
    let (second, picture) = next().unwrap();
    assert_eq!((picture.at(3, 3), picture.at(0, 0)), (GREEN, RED));
    let (third, picture) = next().unwrap();
    assert_eq!(picture.at(3, 3), CLEAR, "the one before was cleared");
    assert_eq!(
        (picture.at(0, 0), picture.at(1, 1)),
        (BLUE, RED),
        "a clear pixel shows what is under it"
    );
    let (fourth, picture) = next().unwrap();
    assert_eq!(
        (picture.at(0, 0), picture.at(7, 5)),
        (RED, GREEN),
        "what was covered came back"
    );
    assert!(next().is_none());
    let delays = [first, second, third, fourth];
    assert_eq!(delays, [50, 0, 10, 300]);
    assert_eq!(
        delays.map(|delay| shown_for(delay).as_millis()),
        [50, 100, 100, 300]
    );
    assert_eq!(frames.plays(), Some(3), "twice more after the first time");
}

#[test]
fn every_kind_plays_the_same() {
    for (name, plays) in [
        ("moving.gif", Some(2)),
        ("moving.png", None),
        ("moving.webp", Some(2)),
    ] {
        let bytes = sample(name);
        assert!(frames::can_move(&bytes), "{name}");
        let mut frames = Frames::open(&bytes).unwrap();
        assert_eq!(frames.size(), [16, 8], "{name}");
        let mut seen = vec![];
        while let Some(delay) = frames.advance() {
            let picture = frames.shown(16).unwrap();
            seen.push((delay, [picture.at(1, 1), picture.at(14, 6)]));
        }
        let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        for ((_, seen), wanted) in seen.iter().zip([[RED, RED], [RED, GREEN], [BLUE, BLUE]]) {
            assert!(
                near(seen[0], wanted[0]) && near(seen[1], wanted[1]),
                "{name}: {seen:?}"
            );
        }
        assert_eq!(seen.len(), 3, "{name}");
        assert_eq!((seen[0].0, seen[2].0), (100, 300), "{name}");
        assert_eq!(frames.plays(), plays, "{name}");
    }
    for still in ["exact.webp", "passes.png", "camera.jpg"] {
        assert!(!frames::can_move(&sample(still)), "{still}");
    }
}

#[test]
fn what_is_clear_stays_clear_whatever_background_the_file_names() {
    let bytes = sample("clear.webp");
    let mut frames = Frames::open(&bytes).unwrap();
    for wanted in [[RED, [0; 4]], [[0; 4], GREEN]] {
        frames.advance().unwrap();
        let picture = frames.shown(8).unwrap();
        assert_eq!([picture.at(1, 1), picture.at(6, 6)], wanted);
    }
}

#[test]
fn damage_ends_an_animation_and_nothing_else() {
    for name in ["moving.gif", "moving.png", "moving.webp"] {
        let whole = sample(name);
        for at in 0..whole.len() {
            let mut bytes = whole.clone();
            bytes[at] ^= 0x55;
            for bytes in [&bytes[..], &whole[..at]] {
                let Some(mut frames) = Frames::open(bytes) else {
                    continue;
                };
                for _ in 0..10 {
                    if frames.advance().is_none() {
                        break;
                    }
                }
            }
        }
    }
}

/// Shows `animation` for `time`, sixty times a second, and gives the colours that came.
fn play(animation: &mut Animation, now: &mut Instant, time: Duration) -> Vec<[u8; 4]> {
    let (end, mut seen, mut last) = (*now + time, vec![], None);
    while *now < end {
        *now += Duration::from_micros(16_667);
        if let Some(frame) = animation.frame(*now, true)
            && last.replace(frame.id) != Some(frame.id)
        {
            seen.push(frame.pixels.at(0, 0));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    seen
}

fn colours(count: usize) -> Vec<[u8; 4]> {
    [RED, GREEN, BLUE].into_iter().cycle().take(count).collect()
}

#[test]
fn a_short_animation_is_kept_and_stops_after_its_last_round() {
    let folder = Folder::new();
    let path = folder.file("a.gif", run(16, 9, Some(1)));
    let mut animation = Animation::new(&path, 100, USUAL_BUDGET, Wake::none());
    let mut now = Instant::now();
    wait_for_first(&mut animation, now);
    let seen = play(&mut animation, &mut now, Duration::from_secs(2));
    assert_eq!(seen, colours(18), "twice, in order");
    assert!(!animation.is_playing());
    assert_eq!(
        (animation.memory, animation.frames.len()),
        (Memory::Whole, 9)
    );
    assert_eq!(
        animation.next_in(now),
        None,
        "nothing is waited for any more"
    );
    animation.toggle();
    let again = play(&mut animation, &mut now, Duration::from_millis(120));
    assert_eq!(again, colours(3), "from the start");
    animation.toggle();
    assert_eq!(animation.next_in(now), None);
    let paused = play(&mut animation, &mut now, Duration::from_secs(1));
    assert_eq!(paused.len(), 1, "it stands still");
    animation.toggle();
    assert_eq!(
        play(&mut animation, &mut now, Duration::from_millis(120)).len(),
        3
    );
}

fn wait_for_first(animation: &mut Animation, now: Instant) {
    crate::testing::wait(|| animation.frame(now, false));
}

#[test]
fn a_long_animation_keeps_no_more_than_the_next_frames() {
    let folder = Folder::new();
    let path = folder.file("a.gif", run(64, 40, Some(0)));
    let frame = 64 * 64 * 4;
    let mut animation = Animation::new(&path, 64, frame * 6, Wake::none());
    let mut now = Instant::now();
    wait_for_first(&mut animation, now);
    let seen = play(&mut animation, &mut now, Duration::from_secs(5));
    assert_eq!(animation.memory, Memory::Passing);
    assert!(
        animation.frames.len() <= AHEAD + 1,
        "{}",
        animation.frames.len()
    );
    // Every round begins with red again: the fortieth is red too.
    let wanted: Vec<_> = colours(40).into_iter().cycle().take(seen.len()).collect();
    assert!(seen.len() > 80, "{}", seen.len());
    assert_eq!(seen, wanted);
}

/// Another frame than the one with `id`, once it is made.
fn other_than(animation: &mut Animation, id: u64, now: Instant) -> u64 {
    crate::testing::wait(|| {
        let frame = animation.frame(now, true)?;
        (frame.id != id).then_some(frame.id)
    })
}

#[test]
fn what_is_out_of_sight_stands_still() {
    let folder = Folder::new();
    let path = folder.file("a.gif", run(8, 6, Some(0)));
    let mut animation = Animation::new(&path, 100, USUAL_BUDGET, Wake::none());
    let now = Instant::now();
    wait_for_first(&mut animation, now);
    let first = animation.frame(now, true).unwrap().id;
    let wait = animation.next_in(now).unwrap();
    assert!(
        wait > Duration::from_millis(30) && wait <= Duration::from_millis(50),
        "{wait:?}"
    );
    animation.frame(now, false);
    assert_eq!(animation.next_in(now), None);
    let later = now + Duration::from_secs(60);
    assert_eq!(
        animation.frame(later, true).unwrap().id,
        first,
        "no hurry after a minute"
    );
    let next = later + Duration::from_millis(50);
    let second = other_than(&mut animation, first, next);
    // The same when nobody could say that it was hidden, as when the computer slept.
    let woken = next + Duration::from_secs(60);
    other_than(&mut animation, second, woken);
    assert_eq!(animation.next_in(woken), Some(Duration::from_millis(50)));
}

#[test]
fn a_still_picture_and_a_huge_one_are_left_to_others() {
    let folder = Folder::new();
    let still = folder.file("still.gif", run(8, 1, Some(0)));
    let mut huge = run(8, 3, Some(0));
    huge[6..10].copy_from_slice(&[255; 4]);
    let huge = folder.file("huge.gif", huge);
    for path in [still, huge, folder.join("none.gif")] {
        let mut animation = Animation::new(&path, 64, USUAL_BUDGET, Wake::none());
        crate::testing::wait(|| {
            animation.frame(Instant::now(), true);
            animation.news.is_none().then_some(())
        });
        assert!(animation.frame(Instant::now(), true).is_none());
        assert_eq!(animation.frames.len(), 0);
    }
}

#[test]
fn frames_are_as_large_as_they_are_shown() {
    let folder = Folder::new();
    let path = folder.file("a.gif", run(64, 3, None));
    let mut animation = Animation::new(&path, 16, USUAL_BUDGET, Wake::none());
    let frame = crate::testing::wait(|| animation.frame(Instant::now(), true));
    assert_eq!((frame.pixels.size(), frame.size), ([16, 16], [64, 64]));
    assert!(animation.fits(16) && !animation.fits(17));
    let mut animation = Animation::new(&path, 64, USUAL_BUDGET, Wake::none());
    crate::testing::wait(|| animation.frame(Instant::now(), true));
    assert!(animation.fits(5000), "it is not larger than that itself");
}
