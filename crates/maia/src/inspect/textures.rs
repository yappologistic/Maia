//! Pictures as the window draws them. Each is given to it once and not again for every frame.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use rune::Pixels;

/// What is kept beyond the pictures of the last frame, in bytes. They share their memory with
/// whoever made them, so this only counts once those have let go: a few screens to scroll back.
const BUDGET: usize = 48 << 20;

/// The pictures that were drawn lately, by the numbers `maia_media` gives them.
#[derive(Default)]
pub struct Textures(RefCell<Kept>, OnceCell<Pixels>);

#[derive(Default)]
struct Kept {
    known: HashMap<u64, Known>,
    bytes: usize,
    frame: u64,
}

struct Known {
    pixels: Pixels,
    bytes: usize,
    used: u64,
}

impl Textures {
    /// The view is built anew: what it does not ask for may go.
    pub fn begin(&self) {
        self.0.borrow_mut().frame += 1;
    }

    /// `pixels`, known by `id`, for an element.
    pub fn of(&self, id: u64, pixels: &maia_media::Pixels) -> Pixels {
        let mut kept = self.0.borrow_mut();
        let frame = kept.frame;
        if let Some(known) = kept.known.get_mut(&id) {
            known.used = frame;
            return known.pixels.clone();
        }
        let made = Pixels::from_shared(pixels.width(), pixels.height(), Arc::clone(pixels.rgba()));
        let known = Known {
            pixels: made.clone(),
            bytes: pixels.bytes(),
            used: frame,
        };
        kept.bytes += known.bytes;
        kept.known.insert(id, known);
        kept.make_room();
        made
    }

    /// Two by two squares, every other one clear: the ground of what can be seen through.
    pub fn squares(&self) -> Pixels {
        let make = || {
            let [on, off] = [[255; 4], [255, 255, 255, 0]];
            Pixels::from_rgba(2, 2, [on, off, off, on].concat())
        };
        self.1.get_or_init(make).clone()
    }
}

impl Kept {
    /// Lets go what was not drawn for the longest time, but nothing of this frame or the last.
    fn make_room(&mut self) {
        if self.bytes <= BUDGET {
            return;
        }
        let mut old: Vec<(u64, u64)> = self
            .known
            .iter()
            .filter(|(_, known)| known.used + 1 < self.frame)
            .map(|(id, known)| (known.used, *id))
            .collect();
        old.sort_unstable();
        for (_, id) in old {
            // Some way below, so as not to be back here with the next picture.
            if self.bytes <= BUDGET / 4 * 3 {
                break;
            }
            if let Some(gone) = self.known.remove(&id) {
                self.bytes -= gone.bytes;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(side: u32) -> maia_media::Pixels {
        maia_media::Pixels::new(side, side, vec![9; (side * side * 4) as usize]).unwrap()
    }

    #[test]
    fn a_picture_is_the_same_one_for_every_frame() {
        let textures = Textures::default();
        let small = picture(4);
        textures.begin();
        let first = textures.of(1, &small).signature();
        textures.begin();
        assert_eq!(textures.of(1, &small).signature(), first);
        assert_ne!(textures.of(2, &small).signature(), first);
    }

    #[test]
    fn what_was_not_drawn_for_long_goes_and_what_is_on_screen_stays() {
        let textures = Textures::default();
        let large = picture(1024);
        let kept = |id| textures.0.borrow().known.contains_key(&id);
        for id in 0..40 {
            textures.begin();
            textures.of(id, &large);
            textures.of(1000, &large);
        }
        assert!(textures.0.borrow().bytes <= BUDGET + large.bytes());
        assert!(kept(1000) && kept(39) && !kept(0));
        // All of one screen, however much that is.
        textures.begin();
        for id in 100..140 {
            textures.of(id, &large);
        }
        assert!((100..140).all(kept));
    }
}
