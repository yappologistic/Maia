//! What moves behind Maia's sign: a slow cloud folded on itself, as ink spreads in water, printed
//! in three strengths of one colour as square dots.
//!
//! It is worked out on a thread of its own, a dot to a pixel, and only while it is looked at.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use maia_base::work::{lock, start};
use rune::{El, ImageFilter, Pixels};

use crate::app::App;

/// The side of a dot with the gap after it, and that gap, in pixels of the screen.
const DOT: f32 = 7.0;
const GAP: usize = 2;
/// Between two pictures of it.
const BEAT: Duration = Duration::from_millis(45);
/// How long it moves before it dries. Nobody reads one page for longer, and a window that is left
/// open costs nothing after that.
const WET: Duration = Duration::from_mins(2);
/// How strong each of the three prints is.
const PRINTS: [u8; 3] = [56, 128, 234];
/// The most dots across or down, however large the window is.
const MOST: u32 = 400;

/// How much is printed, and whether it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sheet {
    across: u32,
    down: u32,
    moves: bool,
}

#[derive(Default)]
struct Wanted {
    sheet: Option<Sheet>,
    is_over: bool,
}

type Shared = Arc<(Mutex<Wanted>, Condvar)>;

/// The ink. It stops when this is dropped.
pub struct Ink {
    shared: Shared,
    dots: Pixels,
    gaps: Pixels,
}

impl Ink {
    /// Dry until it is asked for.
    pub fn new() -> Self {
        let it = Self {
            shared: Shared::default(),
            dots: Pixels::new(),
            gaps: gaps(),
        };
        let (shared, dots) = (Arc::clone(&it.shared), it.dots.clone());
        // Without a thread to print it the ground stays plain.
        start("ink", move || print(&shared, &dots));
        it
    }

    /// The ink over `room`.
    pub fn over(&self, app: &App, room: [f32; 2]) -> El {
        let look = &app.look;
        // Pixels of the screen to a point.
        let density = (app.engines.pictures.density() * app.zoom()).max(0.1);
        // Over a very large sheet the dots are larger, by whole points of the screen.
        let long = room[0].max(room[1]) * density;
        let side = DOT.max((long / MOST as f32).ceil()) / density;
        let [across, down] = room.map(|long| (long / side).ceil().clamp(1.0, MOST as f32) as u32);
        self.want(Some(Sheet {
            across,
            down,
            moves: !app.is_still(),
        }));
        let layer = || {
            rune::el()
                .pin(Some(0.0), Some(0.0), None, None)
                .size(across as f32 * side, down as f32 * side)
                .image_filter(ImageFilter::Nearest)
        };
        rune::el()
            .size(room[0], room[1])
            .a11y_hidden()
            .child(layer().pixels(&self.dots).pixels_tint(look.colors.accent))
            .child(
                layer()
                    .pixels_tile(&self.gaps, [side, side])
                    .pixels_tint(look.colors.sheet),
            )
    }

    /// Nobody looks at it.
    pub fn rest(&self) {
        self.want(None);
    }

    /// Whether it is wanted and is to move.
    #[cfg(test)]
    pub fn moves(&self) -> bool {
        lock(&self.shared.0).sheet.is_some_and(|sheet| sheet.moves)
    }

    fn want(&self, sheet: Option<Sheet>) {
        let (wanted, changed) = &*self.shared;
        let mut wanted = lock(wanted);
        if wanted.sheet != sheet {
            wanted.sheet = sheet;
            changed.notify_one();
        }
    }
}

impl Drop for Ink {
    fn drop(&mut self) {
        let (wanted, changed) = &*self.shared;
        lock(wanted).is_over = true;
        changed.notify_one();
    }
}

/// One dot clear with the gaps after it, which are laid over all of them.
fn gaps() -> Pixels {
    let side = DOT as usize;
    let dot = side - GAP;
    let pixels = (0..side * side).flat_map(|at| {
        let is_gap = at % side >= dot || at / side >= dot;
        [255, 255, 255, if is_gap { 255 } else { 0 }]
    });
    Pixels::from_rgba(DOT as u32, DOT as u32, pixels.collect())
}

/// Prints what is wanted, picture after picture.
fn print(shared: &Shared, dots: &Pixels) {
    let (wanted, changed) = &**shared;
    let (mut done, mut age) = (None, Duration::ZERO);
    let mut cloud = Vec::new();
    loop {
        let sheet = {
            let mut wanted = lock(wanted);
            while !wanted.is_over && (wanted.sheet.is_none() || wanted.sheet == done) {
                // A lock is left whole by whoever panicked with it.
                wanted = changed
                    .wait(wanted)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            match wanted.sheet {
                Some(sheet) if !wanted.is_over => sheet,
                _ => return,
            }
        };
        // Not from nothing: it has spread for a while when it is first seen.
        let time = 8.0 + age.as_secs_f32();
        dots.set(sheet.across, sheet.down, picture(sheet, time, &mut cloud));
        if sheet.moves && age < WET {
            std::thread::sleep(BEAT);
            age += BEAT;
        } else {
            done = Some(sheet);
        }
    }
}

/// The dots of `sheet` at `time`, in white of the strength each has. `cloud` is only kept to be
/// used again.
fn picture(sheet: Sheet, time: f32, cloud: &mut Vec<f32>) -> Vec<u8> {
    let (across, down) = (sheet.across as usize, sheet.down as usize);
    // Worked out at every other dot and in between by its neighbours: a quarter of the work, and
    // the print hides it.
    let wide = across / 2 + 2;
    let high = down / 2 + 2;
    let step = 6.4 / across.max(down) as f32;
    cloud.clear();
    cloud.extend((0..wide * high).map(|at| {
        let (x, y) = ((at % wide) as f32 * step, (at / wide) as f32 * step);
        let fold = layered(x + 0.03 * time, y - 0.02 * time, 3);
        let over = layered(x + 5.2 - 0.025 * time, y + 1.3 + 0.015 * time, 3);
        layered(x + 1.9 * fold, y + 1.9 * over + 0.01 * time, 4)
    }));
    let at = |x: usize, y: usize| cloud.get(y * wide + x).copied().unwrap_or(0.0);
    let mut pixels = vec![255; across * down * 4];
    for (place, [_, _, _, alpha]) in pixels.as_chunks_mut().0.iter_mut().enumerate() {
        let (x, y) = (place % across, place / across);
        let (left, top) = (x / 2, y / 2);
        let (right, below) = ((x % 2) as f32 * 0.5, (y % 2) as f32 * 0.5);
        let upper = between(at(left, top), at(left + 1, top), right);
        let lower = between(at(left, top + 1), at(left + 1, top + 1), right);
        let thick = between(upper, lower, below);
        // Thickest at the top right, and gone toward the bottom left.
        let (u, v) = (x as f32 / across as f32, y as f32 / down as f32);
        let reach = eased(0.3, 1.0, 0.55 * u + 0.65 * (1.0 - v));
        let tone = eased(0.38, 0.72, thick) * reach * 3.0;
        // Even prints, and dots of both only where one turns into the next.
        let edge = eased(0.3, 0.7, tone.fract());
        let print = tone as usize + usize::from(edge > threshold(x, y));
        *alpha = print.checked_sub(1).map_or(0, |print| {
            PRINTS.get(print).or(PRINTS.last()).copied().unwrap_or(0)
        });
    }
    pixels
}

/// From where on a dot takes the stronger print, by its place: an even pattern of four by four.
fn threshold(x: usize, y: usize) -> f32 {
    const EVEN: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    f32::from(EVEN.get(y % 4 * 4 + x % 4).copied().unwrap_or(0)) / 16.0
}

fn between(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

/// How far `x` is on the way from `from` to `to`, slower at both ends.
fn eased(from: f32, to: f32, x: f32) -> f32 {
    let share = ((x - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// Layers of noise, each finer and fainter than the one before and turned against it.
fn layered(mut x: f32, mut y: f32, layers: u32) -> f32 {
    let (mut sum, mut all, mut strength) = (0.0, 0.0, 0.5);
    for _ in 0..layers {
        sum += strength * noise(x, y);
        all += strength;
        strength *= 0.5;
        (x, y) = (1.6 * x + 1.2 * y + 1.7, -1.2 * x + 1.6 * y + 9.2);
    }
    sum / all
}

/// Smooth between the values of the four corners around.
fn noise(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let (u, v) = (eased(0.0, 1.0, x - left), eased(0.0, 1.0, y - top));
    let (left, top) = (left as i32, top as i32);
    let upper = between(corner(left, top), corner(left + 1, top), u);
    let lower = between(corner(left, top + 1), corner(left + 1, top + 1), u);
    between(upper, lower, v)
}

/// A value from 0 to 1 that is always the same for a corner.
fn corner(x: i32, y: i32) -> f32 {
    let mut mixed =
        x.cast_unsigned().wrapping_mul(0x8da6_b343) ^ y.cast_unsigned().wrapping_mul(0xd816_3841);
    mixed ^= mixed >> 13;
    mixed = mixed.wrapping_mul(0x85eb_ca6b);
    mixed ^= mixed >> 16;
    (mixed & 0xffff) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: Sheet = Sheet {
        across: 60,
        down: 40,
        moves: true,
    };

    fn strengths(time: f32) -> Vec<u8> {
        let pixels = picture(SHEET, time, &mut Vec::new());
        pixels.chunks(4).map(|pixel| pixel[3]).collect()
    }

    #[test]
    fn it_is_printed_in_three_strengths_and_leaves_the_corner_of_the_words_free() {
        let dots = strengths(8.0);
        assert_eq!(dots.len(), 60 * 40);
        assert!(dots.iter().all(|dot| *dot == 0 || PRINTS.contains(dot)));
        assert!(dots.contains(&PRINTS[2]));
        let below_left = (30..40).flat_map(|y| (0..15).map(move |x| y * 60 + x));
        assert!(below_left.into_iter().all(|at| dots[at] == 0));
    }

    #[test]
    fn it_moves_slowly() {
        let (now, soon) = (strengths(8.0), strengths(8.5));
        let turned = now.iter().zip(&soon).filter(|(a, b)| a != b).count();
        assert!(turned > 0 && turned < now.len() / 10, "{turned} dots");
    }

    #[test]
    fn one_that_is_still_is_printed_once_and_one_nobody_looks_at_not_at_all() {
        let ink = Ink::new();
        let of = |ink: &Ink| ink.dots.signature();
        let before = of(&ink);
        std::thread::sleep(BEAT);
        assert_eq!(of(&ink), before);
        ink.want(Some(Sheet {
            moves: false,
            ..SHEET
        }));
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while of(&ink) == before && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
        let once = of(&ink);
        assert_ne!(once, before);
        std::thread::sleep(BEAT * 3);
        assert_eq!(of(&ink), once);
    }
}
