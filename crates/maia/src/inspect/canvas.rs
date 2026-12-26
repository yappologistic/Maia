//! A picture as it lies in the place it is looked at in: zoomed, moved, with the ground of what
//! can be seen through, a grid between its pixels when they are large, and a small map.

use maia_media::Pixels;
use maia_media::camera::{Camera, Fit, Original, Place};
use maia_media::colours::glow_strength;
use maia_media::viewer::Seen;
use maia_ui::{Look, empty, icons, style};
use rune::{Color, Drag, El, ImageFilter, Phase, SurfaceFit, Tx};

use super::textures::Textures;

/// From how many points for each of its pixels a picture shows them as squares, and from how many
/// a line lies between them.
const SQUARES: f32 = 3.0;
const GRID: f32 = 12.0;
/// The longer side of the map.
const MAP: f32 = 112.0;

/// Where a picture lies in `place`: left, top, width and height.
pub fn rect(place: &Place, camera: &Camera, of: Original) -> [f32; 4] {
    let scale = place.scale(of, Fit::Inside) * camera.zoom;
    let shown = of.size.map(|side| side as f32 * scale);
    let at = |offset: f32, place: f32, shown: f32| (place - shown) / 2.0 + offset;
    let ([x, y], [wide, high]) = (camera.offset, shown);
    let [left, top] = [at(x, place.size[0], wide), at(y, place.size[1], high)];
    [left, top, wide, high]
}

/// Percent of the size at which its pixels are those of the screen.
pub fn percent(place: &Place, camera: &Camera, of: Original) -> f32 {
    let scale = place.scale(of, Fit::Inside) * camera.zoom;
    scale * place.pixel_ratio * 100.0
}

/// Said in place of a picture that cannot be read.
pub fn failed(look: &Look) -> El {
    let why = "It is damaged, or of a kind Maia does not know.";
    empty(
        look,
        &icons::IMAGE,
        "This picture cannot be shown",
        why,
        None,
    )
}

/// Has what is looked at go along with the pointer that drags it. Whether it moved.
pub fn drag(camera: &mut Camera, drag: &mut Drag, tx: &mut Tx) -> bool {
    if drag.phase == Phase::Down {
        drag.data_xy = camera.offset;
        return false;
    }
    let [x, y] = drag.data_xy;
    camera.offset = [x + drag.dx, y + drag.dy];
    tx.instant();
    true
}

/// The picture where it lies.
pub fn picture(
    look: &Look,
    textures: &Textures,
    seen: &Seen,
    place: &Place,
    camera: &Camera,
) -> El {
    let [x, y, wide, high] = rect(place, camera, seen.of);
    let pixels = textures.of(seen.id, &seen.pixels);
    let each = wide / seen.of.size[0].max(1) as f32;
    // A drawing has no pixels of its own.
    let has_squares = !seen.of.is_drawing && each * place.pixel_ratio >= SQUARES;
    let mut el = rune::el()
        .pin(Some(x), Some(y), None, None)
        .size(wide, high);
    if is_clear(&seen.pixels) {
        el = el.child(ground(look, textures, wide, high));
    }
    let picture = rune::el()
        .pin(Some(0.0), Some(0.0), None, None)
        .size(wide, high)
        .pixels_fit(&pixels, SurfaceFit::Fill)
        .image_filter(if has_squares {
            ImageFilter::Nearest
        } else {
            ImageFilter::Linear
        });
    let lines = has_squares.then(|| grid(look, place, [x, y], each, seen.of.size));
    el.child(picture).children(lines.into_iter().flatten())
}

/// Whether something can be seen through a picture.
fn is_clear(pixels: &Pixels) -> bool {
    let (wide, high) = (pixels.width(), pixels.height());
    // Edges and the middle: what is cut out is clear at one of them.
    let steps = 8;
    let clear = |x: u32, y: u32| pixels.at(x, y)[3] < 250;
    (0..=steps).any(|step| {
        let across = (wide - 1) * step / steps;
        let down = (high - 1) * step / steps;
        [
            (across, 0),
            (across, high - 1),
            (0, down),
            (wide - 1, down),
            (across, high / 2),
        ]
        .into_iter()
        .any(|(x, y)| clear(x, y))
    })
}

/// Squares of two shades, for what is seen through.
fn ground(look: &Look, textures: &Textures, wide: f32, high: f32) -> El {
    let c = &look.colors;
    rune::el()
        .pin(Some(0.0), Some(0.0), None, None)
        .size(wide, high)
        .fill(c.either(maia_theme::CHEQUERED))
        .child(
            rune::el()
                .size(wide, high)
                .pixels_tile(&textures.squares(), [16.0, 16.0])
                .image_filter(ImageFilter::Nearest)
                .pixels_tint(if c.dark {
                    Color::WHITE.alpha(0.07)
                } else {
                    Color::BLACK.alpha(0.08)
                }),
        )
}

/// Lines between the pixels that are in sight, once they are large enough for it.
fn grid(look: &Look, place: &Place, [x, y]: [f32; 2], each: f32, size: [u32; 2]) -> Vec<El> {
    if each < GRID {
        return Vec::new();
    }
    let ink = look.colors.ink.alpha(0.14);
    let thin = 1.0 / place.pixel_ratio.max(1.0);
    // The first and the last line that can be seen.
    let seen = |at: f32, place: f32, count: u32| {
        let first = (-at / each).floor().max(0.0) as u32;
        let last = ((place - at) / each).ceil().max(0.0) as u32;
        first..=last.min(count)
    };
    let across = seen(x, place.size[0], size[0]).map(|line| {
        rune::el()
            .pin(Some(line as f32 * each), Some(0.0), None, None)
            .size(thin, size[1] as f32 * each)
            .fill(ink)
    });
    let down = seen(y, place.size[1], size[1]).map(|line| {
        rune::el()
            .pin(Some(0.0), Some(line as f32 * each), None, None)
            .size(size[0] as f32 * each, thin)
            .fill(ink)
    });
    across.chain(down).collect()
}

/// A little of the picture's own colours around it.
pub fn glow(textures: &Textures, seen: &Seen, size: [f32; 2]) -> Option<El> {
    let colours = seen.colours.as_ref()?;
    let tones: Vec<[u8; 3]> = colours.glow.iter().flatten().copied().collect();
    if tones.is_empty() {
        return None;
    }
    let strength = tones.iter().map(|tone| glow_strength(*tone)).sum::<f32>() / tones.len() as f32;
    let middle = tones.first().copied().unwrap_or_default();
    let bytes = colours.glow.iter().flat_map(|tone| {
        let [red, green, blue] = tone.unwrap_or(middle);
        [red, green, blue, 255]
    });
    // Sixteen pixels, which the screen blends into each other as it enlarges them.
    let pixels = Pixels::new(4, 4, bytes.collect::<Vec<u8>>())?;
    let texture = textures.of(seen.id ^ (1 << 63), &pixels);
    Some(
        rune::el()
            .pin(Some(0.0), Some(0.0), None, None)
            .size(size[0], size[1])
            .opacity(0.10 + 0.22 * strength.clamp(0.0, 1.0))
            .pixels_fit(&texture, SurfaceFit::Fill),
    )
}

/// Where one is in a picture of which only a part is seen, in the corner of its place. Nothing
/// when all of it is there.
pub fn map(
    look: &Look,
    textures: &Textures,
    seen: &Seen,
    place: &Place,
    camera: &Camera,
) -> Option<El> {
    let [x, y, wide, high] = rect(place, camera, seen.of);
    let is_whole = wide <= place.size[0] + 1.0 && high <= place.size[1] + 1.0;
    if is_whole || place.size[0] < MAP * 2.0 || place.size[1] < MAP * 1.6 {
        return None;
    }
    let scale = MAP / wide.max(high);
    let small = [(wide * scale).max(12.0), (high * scale).max(12.0)];
    // The part in sight, between 0 and 1.
    let part = |at: f32, place: f32, shown: f32| {
        let from = (-at / shown).clamp(0.0, 1.0);
        let to = ((place - at) / shown).clamp(0.0, 1.0);
        [from, (to - from).max(0.0)]
    };
    let [left, across] = part(x, place.size[0], wide);
    let [top, down] = part(y, place.size[1], high);
    let pixels = textures.of(seen.id, &seen.pixels);
    let frame = rune::el()
        .pin(Some(left * small[0]), Some(top * small[1]), None, None)
        .size((across * small[0]).max(4.0), (down * small[1]).max(4.0))
        .radius(look.corner(2.0))
        .border(1.5, look.colors.accent);
    let map = rune::el()
        .pin(None, None, Some(12.0), Some(12.0))
        .size(small[0], small[1])
        .radius(look.corner(style::TINY))
        .clip_rounded(look.corner(style::TINY))
        .fill(look.colors.raised)
        .border(1.0, look.colors.edge)
        .pixels_fit(&pixels, SurfaceFit::Fill)
        .child(frame);
    Some(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place = Place {
        size: [400.0, 300.0],
        pixel_ratio: 2.0,
    };

    #[test]
    fn a_picture_lies_in_the_middle_until_it_is_moved() {
        let mut camera = Camera::default();
        let wide = Original {
            size: [800, 200],
            is_drawing: false,
        };
        assert_eq!(rect(&PLACE, &camera, wide), [0.0, 100.0, 400.0, 100.0]);
        assert_eq!(percent(&PLACE, &camera, wide), 100.0);
        camera.zoom = 2.0;
        camera.offset = [10.0, -5.0];
        assert_eq!(rect(&PLACE, &camera, wide), [-190.0, 45.0, 800.0, 200.0]);
    }

    #[test]
    fn a_picture_with_a_clear_edge_is_told_from_a_photo() {
        let full = Pixels::new(4, 4, vec![255; 64]).unwrap();
        assert!(!is_clear(&full));
        let mut bytes = vec![255; 64];
        bytes[3] = 0;
        assert!(is_clear(&Pixels::new(4, 4, bytes).unwrap()));
    }

    #[test]
    fn lines_lie_between_pixels_only_when_they_are_large_and_in_sight() {
        let look = Look::new(maia_theme::by_id("").colors());
        assert!(grid(&look, &PLACE, [0.0; 2], 11.0, [9, 9]).is_empty());
        let count = |x, y| grid(&look, &PLACE, [x, y], 20.0, [1000, 1000]).len();
        assert_eq!(count(0.0, 0.0), 21 + 16);
        assert_eq!(count(-10_000.0, -10_000.0), 21 + 16);
    }
}
