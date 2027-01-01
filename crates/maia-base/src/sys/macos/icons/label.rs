//! The folder of macOS in the colour of a label, as the Finder shows it since macOS 26.
//!
//! macOS gives programs the blue folder only. The Finder's own look like that one in another colour:
//! for each dot they have the colour of the label, darker where the blue one is dark and with white
//! in it where that is light. That was read off pictures of both.

use objc2::available;

/// The colours that macOS has for labels: red, orange, yellow, green, blue, purple and gray.
const COLOURS: [[u8; 3]; 7] = [
    [255, 56, 60],
    [255, 141, 40],
    [255, 204, 0],
    [52, 199, 89],
    [0, 136, 255],
    [203, 48, 224],
    [142, 142, 147],
];
/// What becomes of the colour where red, green and blue of the blue folder are [`FIRST`] in all, and
/// then for every [`STEP`] more: how much of its light is left, and how much white comes to it.
const TONES: [[f32; 2]; 15] = [
    [0.621, 0.0],
    [0.669, 0.0],
    [0.709, 0.0],
    [0.744, 0.0],
    [0.785, 0.0],
    [0.819, 0.0],
    [0.862, 0.0],
    [0.904, 0.0],
    [0.943, 0.0],
    [0.990, 0.0],
    [0.970, 0.032],
    [0.918, 0.081],
    [0.886, 0.122],
    [0.710, 0.220],
    [0.761, 0.234],
];
const FIRST: f32 = 432.0;
const STEP: f32 = 12.0;
/// The blue folder on the whole, and how far from it one can be and still be that one. People can
/// have all folders in another colour, and then the Finder's is not known.
const BLUE: [u32; 3] = [92, 191, 235];
const NEAR: u32 = 12;

/// Whether the Finder of this macOS shows the label of a folder in the folder.
pub(super) fn is_shown() -> bool {
    // To a program that was made for an older one macOS 26 says that it is 16.
    available!(macos = 16.0)
}

/// Gives the folder in `rgba` the colour of `label`. Leaves it alone where it is not the blue one.
pub(super) fn colour(rgba: &mut [u8], label: usize) {
    let (pixels, _) = rgba.as_chunks_mut::<4>();
    let Some(colour) = COLOURS.get(label).filter(|_| is_blue(pixels)) else {
        return;
    };
    let colour = colour.map(light);
    for [red, green, blue, _] in pixels {
        let sum = f32::from(*red) + f32::from(*green) + f32::from(*blue);
        let [kept, white] = tone(sum);
        let [r, g, b] = colour.map(|light| byte(light * kept + white));
        (*red, *green, *blue) = (r, g, b);
    }
}

fn is_blue(pixels: &[[u8; 4]]) -> bool {
    let (mut all, mut count) = ([0_u32; 3], 0);
    for [red, green, blue, alpha] in pixels {
        if *alpha == u8::MAX {
            count += 1;
            for (all, colour) in all.iter_mut().zip([red, green, blue]) {
                *all += u32::from(*colour);
            }
        }
    }
    let is_near = |(all, of_blue): (u32, u32)| (all / count).abs_diff(of_blue) <= NEAR;
    count > 0 && all.into_iter().zip(BLUE).all(is_near)
}

fn tone(sum: f32) -> [f32; 2] {
    // The shadow around it has no colour, and stays black.
    let mut before = (0.0, [0.0, 0.0]);
    let mut ends = FIRST;
    for [light, white_there] in TONES {
        if sum < ends {
            let (from, [kept, white]) = before;
            let part = (sum - from) / (ends - from);
            return [
                kept + (light - kept) * part,
                white + (white_there - white) * part,
            ];
        }
        before = (ends, [light, white_there]);
        ends += STEP;
    }
    before.1
}

/// How much light a colour of a screen is, and the colour for that much light.
fn light(colour: u8) -> f32 {
    let colour = f32::from(colour) / 255.0;
    if colour <= 0.04045 {
        colour / 12.92
    } else {
        ((colour + 0.055) / 1.055).powf(2.4)
    }
}

fn byte(light: f32) -> u8 {
    let colour = if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    };
    (colour * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dots of the blue folder, and of the red, the blue and the gray one at the same places, as the
    /// Finder of macOS 26 shows them: the top edge, the middle and the bottom.
    const SEEN: [[[u8; 3]; 4]; 4] = [
        [
            [136, 216, 249],
            [255, 136, 138],
            [129, 172, 255],
            [175, 175, 178],
        ],
        [
            [107, 202, 243],
            [255, 77, 80],
            [54, 143, 255],
            [148, 148, 153],
        ],
        [
            [89, 189, 234],
            [242, 53, 56],
            [0, 129, 242],
            [134, 134, 139],
        ],
        [
            [71, 175, 224],
            [225, 48, 52],
            [0, 119, 225],
            [124, 124, 129],
        ],
    ];

    #[test]
    fn a_folder_with_a_label_is_the_finders() {
        for (place, label) in [(1, 0), (2, 4), (3, 6)] {
            let mut rgba: Vec<u8> = vec![];
            for seen in SEEN {
                let [r, g, b] = seen[0];
                rgba.extend([r, g, b, 255]);
            }
            rgba.extend([0, 0, 0, 90]);
            colour(&mut rgba, label);
            let (dots, _) = rgba.as_chunks::<4>();
            for (dot, seen) in dots.iter().zip(SEEN) {
                let seen = seen[place];
                let far = (0..3).map(|at| dot[at].abs_diff(seen[at])).max();
                assert!(far <= Some(4), "{dot:?} and not {seen:?}");
            }
            assert_eq!(dots[4], [0, 0, 0, 90], "its shadow");
        }
    }

    #[test]
    fn a_folder_that_is_not_blue_stays_as_it_is() {
        let green = [60, 190, 100, 255].repeat(4);
        let mut rgba = green.clone();
        colour(&mut rgba, 0);
        assert_eq!(rgba, green);
    }
}
