//! The colours of one picture: its tone at a glance, the few it is mostly made of, and what
//! glows behind it.

use crate::pixels::Pixels;

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// A colour and the part of the picture that has it, from 0 to 1.
pub type Share = (Rgb, f32);

/// What is worked out with every thumbnail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colours {
    /// Its colour at a glance. None when nothing of it can be seen.
    pub tone: Option<Rgb>,
    /// The colours it is mostly made of, at most five, the largest share first.
    pub palette: Vec<Share>,
    /// Its colours by place, in four rows of four, a little brighter than they are: what the
    /// glow behind it is painted from.
    pub glow: [Option<Rgb>; 16],
}

impl Colours {
    /// Works them out.
    pub fn of(pixels: &Pixels) -> Self {
        Self {
            tone: tone(pixels),
            palette: palette(pixels),
            glow: glow(pixels),
        }
    }
}

/// The most colours of a palette.
const MOST: usize = 5;
/// A pixel is looked at in each field of a grid this fine: enough for shares in percent.
const GRID: u32 = 40;
/// Rounds of moving the colours towards what they stand for. More change nothing to be seen.
const ROUNDS: usize = 8;

type Light = [f32; 3];

/// One pixel from each field of a grid of `steps` × `steps`.
fn samples(pixels: &Pixels, steps: u32) -> impl Iterator<Item = [u8; 4]> {
    let at =
        move |step: u32, side: u32| (u64::from(step) * u64::from(side) / u64::from(steps)) as u32;
    let [width, height] = pixels.size();
    (0..steps).flat_map(move |y| (0..steps).map(move |x| pixels.at(at(x, width), at(y, height))))
}

/// How far apart two colours are. Green counts most and blue least, roughly as the eye does.
fn distance(a: Light, b: Light) -> f32 {
    let [red, green, blue] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    2.0 * red * red + 4.0 * green * green + 3.0 * blue * blue
}

/// The colours a picture is mostly made of, with their shares, the largest first.
pub fn palette(pixels: &Pixels) -> Vec<Share> {
    let seen: Vec<Light> = samples(pixels, GRID)
        .filter(|pixel| pixel[3] >= 128)
        .map(|[red, green, blue, _]| [red, green, blue].map(f32::from))
        .collect();
    let Some(&middle) = seen.get(seen.len() / 2) else {
        return vec![];
    };
    // Begin far apart: each new one is the pixel farthest from all there are.
    let mut centres = vec![middle];
    let mut apart: Vec<f32> = seen.iter().map(|&pixel| distance(pixel, middle)).collect();
    while centres.len() < MOST {
        let farthest = apart
            .iter()
            .zip(&seen)
            .max_by(|(a, _), (b, _)| a.total_cmp(b));
        let Some((_, &next)) = farthest.filter(|(apart, _)| **apart > 1.0) else {
            break;
        };
        centres.push(next);
        for (apart, &pixel) in apart.iter_mut().zip(&seen) {
            *apart = apart.min(distance(pixel, next));
        }
    }
    let mut counts = vec![];
    for _ in 0..ROUNDS {
        let mut sums = vec![([0.0; 3], 0.0_f32); centres.len()];
        for &pixel in &seen {
            let (mut nearest, mut least) = (0, f32::MAX);
            for (index, &centre) in centres.iter().enumerate() {
                let apart = distance(pixel, centre);
                if apart < least {
                    (nearest, least) = (index, apart);
                }
            }
            if let Some((sum, count)) = sums.get_mut(nearest) {
                *sum = add(*sum, pixel);
                *count += 1.0;
            }
        }
        let mut moved = false;
        for (centre, (sum, count)) in centres.iter_mut().zip(&sums) {
            if *count > 0.0 {
                let middle = sum.map(|value| value / count);
                moved |= distance(middle, *centre) > 0.0;
                *centre = middle;
            }
        }
        counts = sums.into_iter().map(|(_, count)| count).collect();
        if !moved {
            break;
        }
    }
    together(centres, &counts, seen.len() as f32)
}

/// Two that look alike become one, and what nothing has goes.
fn together(centres: Vec<Light>, counts: &[f32], total: f32) -> Vec<Share> {
    const ALIKE: f32 = 9.0 * 144.0;
    let mut out: Vec<(Light, f32)> = vec![];
    for (centre, &count) in centres.into_iter().zip(counts) {
        if count == 0.0 {
            continue;
        }
        match out
            .iter_mut()
            .find(|(known, _)| distance(*known, centre) < ALIKE)
        {
            Some((_, share)) => *share += count / total,
            None => out.push((centre, count / total)),
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.into_iter()
        .map(|(colour, share)| (colour.map(|value| value as u8), share))
        .collect()
}

fn add(a: Light, b: Light) -> Light {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Farther from grey by `more`, within what a colour can be.
fn livelier(colour: Light, more: f32) -> Light {
    let grey = colour.iter().sum::<f32>() / 3.0;
    colour.map(|value| (grey + (value - grey) * more).clamp(0.0, 1.0))
}

fn bytes(colour: Light) -> Rgb {
    colour.map(|value| (value * 255.0) as u8)
}

/// The picture's colour at a glance. Vivid pixels count most, so that a red flower on grey is
/// red and not brown.
pub fn tone(pixels: &Pixels) -> Option<Rgb> {
    let (mut sum, mut total) = ([0.0; 3], 0.0);
    for pixel in samples(pixels, 24) {
        let [red, green, blue, alpha] = pixel.map(|value| f32::from(value) / 255.0);
        let (high, low) = (red.max(green).max(blue), red.min(green).min(blue));
        let vivid = if high > 0.0 { (high - low) / high } else { 0.0 };
        let weight = alpha * (0.08 + vivid * vivid * high);
        sum = add(sum, [red, green, blue].map(|value| value * weight));
        total += weight;
    }
    if total <= 0.0 {
        return None;
    }
    let colour = livelier(sum.map(|value| value / total), 1.35);
    let lift = 0.15 * (1.0 - colour.into_iter().fold(0.0, f32::max));
    Some(bytes(colour.map(|value| value + lift)))
}

/// Its colours by place, in four rows of four.
pub fn glow(pixels: &Pixels) -> [Option<Rgb>; 16] {
    /// Pixels looked at along each side of a field.
    const ALONG: u32 = 6;
    let mut sums = [([0.0; 3], 0.0_f32); 16];
    for (index, pixel) in (0_u32..).zip(samples(pixels, 4 * ALONG)) {
        let (x, y) = (index % (4 * ALONG) / ALONG, index / (4 * ALONG) / ALONG);
        let [red, green, blue, alpha] = pixel;
        if let Some((sum, count)) = sums.get_mut((y * 4 + x) as usize)
            && alpha >= 64
        {
            *sum = add(*sum, [red, green, blue].map(f32::from));
            *count += 1.0;
        }
    }
    sums.map(|(sum, count)| {
        (count > 0.0).then(|| bytes(livelier(sum.map(|value| value / count / 255.0), 1.3)))
    })
}

/// How strongly the glow shows on a background: less on a light one, where colour shows more.
pub fn glow_strength([red, green, blue]: Rgb) -> f32 {
    let light = f32::from(red) * 0.3 + f32::from(green) * 0.59 + f32::from(blue) * 0.11;
    if light > 127.5 { 0.28 } else { 0.5 }
}

/// Hue in degrees, and saturation and lightness from 0 to 1.
pub fn hue(colour: Rgb) -> (f32, f32, f32) {
    let [red, green, blue] = colour.map(|value| f32::from(value) / 255.0);
    let (high, low) = (red.max(green).max(blue), red.min(green).min(blue));
    let (light, range) = (f32::midpoint(high, low), high - low);
    if range < 1e-4 {
        return (0.0, 0.0, light);
    }
    let saturation = range / (1.0 - (2.0 * light - 1.0).abs()).max(1e-4);
    let hue = if red >= green && red >= blue {
        60.0 * ((green - blue) / range).rem_euclid(6.0)
    } else if green >= blue {
        60.0 * ((blue - red) / range + 2.0)
    } else {
        60.0 * ((red - green) / range + 4.0)
    };
    (hue, saturation.min(1.0), light)
}

/// How much of a colour is seen as one: none in what is nearly black, white or grey.
fn colourful((_, saturation, light): (f32, f32, f32)) -> f32 {
    (saturation * (1.0 - (light - 0.5).abs() * 1.4)).max(0.0)
}

/// The number a picture sorts by: the hue of the most colourful of its larger colours, from
/// red to violet, light before dark. Those without a colour come last, from white to black.
pub(crate) fn sort_number(palette: &[Share]) -> u64 {
    /// Before every number of a picture without a colour.
    const GREY: u64 = 1 << 32;
    let darkness = |light: f32| ((1.0 - light) * 999.0) as u64;
    let best = palette
        .iter()
        .filter(|(_, share)| *share >= 0.08)
        .map(|&(colour, share)| (hue(colour), share.sqrt()))
        .max_by(|(a, x), (b, y)| (x * colourful(*a)).total_cmp(&(y * colourful(*b))));
    match best {
        Some((parts @ (hue, _, light), _)) if colourful(parts) >= 0.14 => {
            // The reds just short of a full turn belong to the others.
            let hue = (hue + 15.0).rem_euclid(360.0);
            (hue * 10.0) as u64 * 1000 + darkness(light)
        }
        _ => {
            let light = palette.first().map_or(0.5, |&(colour, _)| hue(colour).2);
            GREY + darkness(light)
        }
    }
}

/// A colour as it is written on the web: `#E9C46A`.
pub fn hex([red, green, blue]: Rgb) -> String {
    format!("#{red:02X}{green:02X}{blue:02X}")
}
