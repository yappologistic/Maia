//! The frames of an animation, one put over the other as its file says.

use rune_codecs::gif::{DisposalMethod, GifDecoder, Repeat};
use rune_codecs::png::{ApngDecoder, BlendOp, DisposeOp};
use rune_codecs::{AlphaMode, DecodeLimits};
use rune_webp::{AnimDecoder, LoopCount};

use crate::picture::scale::{fit, shrink};
use crate::pixels::{PIXEL, Pixels};

/// The largest picture that is played, in pixels. Of a larger one its thumbnail is shown.
const MOST_PIXELS: u64 = 32 << 20;
/// What a decoder may take: a frame, the picture and what is read.
const MOST_BYTES: usize = 512 << 20;

/// What becomes of a frame before the next is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Stays,
    Cleared,
    /// What was under it comes back.
    Undone,
}

/// A frame's place in the picture, in pixels and cut at its edges.
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

enum Source<'a> {
    Gif(GifDecoder<'a>),
    Png(Box<ApngDecoder<'a>>),
    /// Its decoder puts the frames together itself.
    Webp(Box<AnimDecoder<'a>>),
}

/// Reads an animation from the start to the end, once.
pub(super) struct Frames<'a> {
    source: Source<'a>,
    size: [u32; 2],
    /// The picture as the last frame left it.
    canvas: Vec<u8>,
    frame: Vec<u8>,
    last: Option<(Place, After)>,
    /// What the last frame covered, when it is to come back.
    under: Vec<u8>,
}

/// Whether a file that begins like this can be an animation.
pub(super) fn can_move(start: &[u8]) -> bool {
    let has = |mark: &[u8]| memchr::memmem::find(start, mark).is_some();
    // The marks of PNG and WebP come before the first pixels.
    start.starts_with(b"GIF8")
        || start.starts_with(b"\x89PNG") && has(b"acTL")
        || start.starts_with(b"RIFF") && has(b"ANIM")
}

impl<'a> Frames<'a> {
    /// None for a file of another kind, or one too large. A single frame is no reason.
    pub(super) fn open(bytes: &'a [u8]) -> Option<Self> {
        let (source, size) = if bytes.starts_with(b"GIF8") {
            let limits = DecodeLimits::new(1 << 16, 1 << 16, MOST_PIXELS, MOST_BYTES);
            let decoder = GifDecoder::new(bytes, limits).ok()?;
            let size = [decoder.info().width, decoder.info().height].map(u32::from);
            (Source::Gif(decoder), size)
        } else if bytes.starts_with(b"\x89PNG") {
            let limits = DecodeLimits::new(1 << 16, 1 << 16, MOST_PIXELS, MOST_BYTES);
            let decoder = ApngDecoder::new(bytes, limits).ok()?;
            let size = [decoder.info().width, decoder.info().height];
            (Source::Png(Box::new(decoder)), size)
        } else {
            let limits = rune_webp::DecodeLimits::new(1 << 14, 1 << 14, MOST_PIXELS, MOST_BYTES);
            let mut decoder = AnimDecoder::new(bytes, limits).ok()?;
            // Browsers do not paint the background either that a file may name.
            decoder.set_background_color([0; 4]);
            let size = [decoder.info().width, decoder.info().height];
            (Source::Webp(Box::new(decoder)), size)
        };
        let pixels = u64::from(size[0]) * u64::from(size[1]);
        if pixels == 0 || pixels > MOST_PIXELS {
            return None;
        }
        Some(Self {
            source,
            size,
            canvas: vec![0; pixels as usize * PIXEL],
            frame: vec![],
            last: None,
            under: vec![],
        })
    }

    pub(super) fn size(&self) -> [u32; 2] {
        self.size
    }

    /// How many times it plays, None for ever. A GIF says so with its first frame.
    pub(super) fn plays(&self) -> Option<u32> {
        match &self.source {
            // It counts how often it is repeated.
            Source::Gif(decoder) => match decoder.repeat() {
                Repeat::Finite(more) => Some(u32::from(more) + 1),
                Repeat::Infinite => None,
            },
            Source::Png(decoder) => {
                Some(decoder.animation_control().num_plays).filter(|plays| *plays > 0)
            }
            Source::Webp(decoder) => match decoder.info().loop_count {
                LoopCount::Forever => None,
                LoopCount::Times(times) => Some(u32::from(times.get())),
            },
        }
    }

    /// Goes to the next frame and gives how many milliseconds the file wants it shown. None
    /// at the end, or where the file is damaged.
    pub(super) fn advance(&mut self) -> Option<u32> {
        let first = self.last.is_none();
        self.settle_last();
        match &mut self.source {
            Source::Gif(decoder) => {
                let info = decoder.next_frame_into(&mut self.frame).ok()??;
                let after = match info.dispose {
                    DisposalMethod::Background => After::Cleared,
                    DisposalMethod::Previous => After::Undone,
                    _ => After::Stays,
                };
                let corner = [info.left, info.top].map(u32::from);
                let size = [info.width, info.height].map(u32::from);
                self.draw(corner, size, true, after);
                Some(info.delay_ms())
            }
            Source::Png(decoder) => {
                let info = decoder.next_frame_into(AlphaMode::Straight, &mut self.frame);
                let info = info.ok()??;
                let after = match info.dispose_op {
                    DisposeOp::None => After::Stays,
                    // Nothing was there before the first.
                    DisposeOp::Previous if !first => After::Undone,
                    _ => After::Cleared,
                };
                let corner = [info.x_offset, info.y_offset];
                let size = [info.width, info.height];
                self.draw(corner, size, info.blend_op == BlendOp::Over, after);
                Some(info.delay_ms() as u32)
            }
            Source::Webp(decoder) => decoder
                .read_frame_into(&mut self.canvas, rune_webp::AlphaMode::Straight)
                .ok()?,
        }
    }

    /// The picture as it is now, made to fit a square of `side`.
    pub(super) fn shown(&self, side: u32) -> Option<Pixels> {
        let [width, height] = self.size;
        if fit(self.size, side) == self.size {
            return Pixels::new(width, height, self.canvas.as_slice());
        }
        let (rgba, [width, height]) = shrink(self.canvas.clone(), self.size, side);
        Pixels::new(width, height, rgba)
    }

    fn settle_last(&mut self) {
        let Some((place, after)) = self.last.take() else {
            return;
        };
        if after == After::Stays || place.width == 0 {
            return;
        }
        let mut under = self.under.chunks_exact(place.width * PIXEL);
        for row in rows(&mut self.canvas, self.size, place) {
            match (after, under.next()) {
                (After::Undone, Some(under)) => row.copy_from_slice(under),
                _ => row.fill(0),
            }
        }
    }

    /// Draws the frame that was read: over what is there, or in its place.
    fn draw(&mut self, corner: [u32; 2], size: [u32; 2], over: bool, after: After) {
        let [left, top] = [corner[0].min(self.size[0]), corner[1].min(self.size[1])];
        let place = Place {
            left: left as usize,
            top: top as usize,
            width: size[0].min(self.size[0] - left) as usize,
            height: size[1].min(self.size[1] - top) as usize,
        };
        self.last = Some((place, after));
        if place.width == 0 || size[0] == 0 {
            return;
        }
        if after == After::Undone {
            self.under.clear();
            for row in rows(&mut self.canvas, self.size, place) {
                self.under.extend_from_slice(row);
            }
        }
        let frame = self.frame.chunks_exact(size[0] as usize * PIXEL);
        for (row, from) in rows(&mut self.canvas, self.size, place).zip(frame) {
            if over {
                let (to, _) = row.as_chunks_mut::<PIXEL>();
                let (from, _) = from.as_chunks::<PIXEL>();
                to.iter_mut()
                    .zip(from)
                    .for_each(|(to, from)| blend(to, *from));
            } else {
                row.iter_mut().zip(from).for_each(|(to, from)| *to = *from);
            }
        }
    }
}

/// The part of each row of `canvas` that is in `place`.
fn rows(canvas: &mut [u8], size: [u32; 2], place: Place) -> impl Iterator<Item = &mut [u8]> {
    let part = place.left * PIXEL..(place.left + place.width) * PIXEL;
    canvas
        .chunks_exact_mut(size[0] as usize * PIXEL)
        .skip(place.top)
        .take(place.height)
        .filter_map(move |row| row.get_mut(part.clone()))
}

/// Puts `top` over `under`, neither multiplied by its alpha.
fn blend(under: &mut [u8; 4], top: [u8; 4]) {
    let alpha = u32::from(top[3]);
    match alpha {
        0 => {}
        255 => *under = top,
        _ => {
            // Both shares as parts of 255 × 255.
            let above = alpha * 255;
            let below = u32::from(under[3]) * (255 - alpha);
            let all = above + below;
            let mix = |top: u8, under: u8| {
                ((u32::from(top) * above + u32::from(under) * below + all / 2) / all) as u8
            };
            *under = [
                mix(top[0], under[0]),
                mix(top[1], under[1]),
                mix(top[2], under[2]),
                ((all + 127) / 255) as u8,
            ];
        }
    }
}
