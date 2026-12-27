//! Colour profiles: a photo in Display P3 or Adobe RGB looks washed out when its numbers are
//! taken for sRGB.
//!
//! Only profiles that are three curves and a matrix are followed, which is what cameras, phones
//! and screens write. Those for printers are tables that need far more.

use std::sync::LazyLock;

use super::header::At;
use crate::pixels::PIXEL;

/// How finely the way back to sRGB is looked up.
const LEVELS: usize = 4096;

/// Turns the colours of a profile into sRGB.
pub(crate) struct ToSrgb {
    /// Light by the value in the file, for red, green and blue.
    curves: [[f32; 256]; 3],
    matrix: [[f32; 3]; 3],
}

impl ToSrgb {
    /// From an ICC profile. `None` when it is one not followed here, or sRGB by another name.
    pub(crate) fn new(profile: &[u8]) -> Option<Self> {
        if profile.get(16..20)? != b"RGB " || profile.get(20..24)? != b"XYZ " {
            return None;
        }
        // A profile with tables means them to be used.
        if tag(profile, *b"A2B0").is_some() {
            return None;
        }
        let [red, green, blue] = [b"rXYZ", b"gXYZ", b"bXYZ"].map(|name| colour(profile, *name));
        let columns = [red?, green?, blue?];
        let curves = [b"rTRC", b"gTRC", b"bTRC"].map(|name| curve(profile, *name));
        let [red, green, blue] = curves;
        let curves = [red?, green?, blue?];
        let matrix = SRGB_FROM_XYZ.map(|row| {
            columns.map(|column| row.iter().zip(column).map(|(a, b)| a * b).sum::<f32>())
        });
        let found = Self { curves, matrix };
        found.differs().then_some(found)
    }

    /// Whether any of a few colours comes out more than a hair different.
    fn differs(&self) -> bool {
        const TRIED: [[u8; 3]; 9] = [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [128, 128, 128],
            [40, 40, 40],
            [200, 120, 60],
            [60, 200, 120],
            [120, 60, 200],
            [255, 255, 255],
        ];
        TRIED.iter().any(|&colour| {
            let near = |(a, b): (u8, u8)| a.abs_diff(b) <= 2;
            !self.convert(colour).into_iter().zip(colour).all(near)
        })
    }

    #[inline]
    fn convert(&self, colour: [u8; 3]) -> [u8; 3] {
        let mut light = [0.0; 3];
        for ((light, curve), value) in light.iter_mut().zip(&self.curves).zip(colour) {
            *light = curve.get(usize::from(value)).copied().unwrap_or(0.0);
        }
        self.matrix.map(|row| {
            let [a, b, c] = row;
            let [red, green, blue] = light;
            to_srgb(a * red + b * green + c * blue)
        })
    }

    /// Converts RGBA pixels in place.
    pub(crate) fn apply(&self, rgba: &mut [u8]) {
        for [red, green, blue, _] in rgba.as_chunks_mut::<PIXEL>().0 {
            [*red, *green, *blue] = self.convert([*red, *green, *blue]);
        }
    }
}

/// From light as profiles measure it (under D50) to the light of sRGB's red, green and blue.
const SRGB_FROM_XYZ: [[f32; 3]; 3] = [
    [3.134_051_3, -1.617_027_7, -0.490_652_2],
    [-0.978_762_7, 1.916_142_2, 0.033_449_63],
    [0.071_942_6, -0.228_971_2, 1.405_218_3],
];

fn to_srgb(light: f32) -> u8 {
    static TABLE: LazyLock<Vec<u8>> = LazyLock::new(|| {
        (0..=LEVELS)
            .map(|level| {
                // Finer in the dark, where a step of light is seen most.
                let light = (level as f32 / LEVELS as f32).powi(2);
                let value = if light <= 0.003_130_8 {
                    light * 12.92
                } else {
                    1.055 * light.powf(1.0 / 2.4) - 0.055
                };
                (value * 255.0 + 0.5) as u8
            })
            .collect()
    });
    let level = light.clamp(0.0, 1.0).sqrt() * LEVELS as f32 + 0.5;
    TABLE.get(level as usize).copied().unwrap_or(255)
}

/// The part of the profile called `name`.
fn tag(profile: &[u8], name: [u8; 4]) -> Option<&[u8]> {
    // Real profiles have about ten.
    let count = profile.be32(128)?.min(100) as usize;
    let entry = profile
        .get(132..)?
        .as_chunks::<12>()
        .0
        .iter()
        .take(count)
        .find(|entry| entry.starts_with(&name))?;
    let (start, length) = (entry.be32(4)? as usize, entry.be32(8)? as usize);
    profile.get(start..start.checked_add(length)?)
}

/// A number with 16 bits before the point and 16 behind it.
fn fixed(bytes: &[u8], at: usize) -> Option<f32> {
    Some(bytes.be32(at)?.cast_signed() as f32 / 65_536.0)
}

fn colour(profile: &[u8], name: [u8; 4]) -> Option<[f32; 3]> {
    let body = tag(profile, name)?;
    body.starts_with(b"XYZ ").then_some(())?;
    Some([fixed(body, 8)?, fixed(body, 12)?, fixed(body, 16)?])
}

fn curve(profile: &[u8], name: [u8; 4]) -> Option<[f32; 256]> {
    let body = tag(profile, name)?;
    match body.get(..4)? {
        b"curv" => listed_curve(body),
        b"para" => formula(body),
        _ => None,
    }
}

fn listed_curve(body: &[u8]) -> Option<[f32; 256]> {
    let count = body.be32(8)? as usize;
    let listed = body.get(12..12_usize.checked_add(count.checked_mul(2)?)?)?;
    let value = |index: usize| {
        let two = listed.get(index * 2..)?.first_chunk()?;
        Some(f32::from(u16::from_be_bytes(*two)))
    };
    let mut curve = [0.0; 256];
    for (out, x) in curve.iter_mut().zip(inputs()) {
        *out = match count {
            0 => x,
            // A single one is a power, with 8 bits behind the point.
            1 => x.powf(value(0)? / 256.0),
            _ => {
                let at = x * (count - 1) as f32;
                let before = (at as usize).min(count - 2);
                let share = at - before as f32;
                (value(before)? * (1.0 - share) + value(before + 1)? * share) / 65_535.0
            }
        };
    }
    Some(curve)
}

#[expect(
    clippy::many_single_char_names,
    reason = "these are the names in the standard"
)]
fn formula(body: &[u8]) -> Option<[f32; 256]> {
    let kind = body.be32(8)? >> 16;
    let number = |index: usize| fixed(body, 12 + index * 4);
    let power = number(0)?;
    // y = (a x + b)^g + e from d on, and c x + f below it.
    let [a, b, c, d, e, f] = match kind {
        0 => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        1 | 2 => {
            let (a, b) = (number(1)?, number(2)?);
            let above = if kind == 2 { number(3)? } else { 0.0 };
            [a, b, 0.0, -b / a, above, above]
        }
        3 => [number(1)?, number(2)?, number(3)?, number(4)?, 0.0, 0.0],
        4 => [
            number(1)?,
            number(2)?,
            number(3)?,
            number(4)?,
            number(5)?,
            number(6)?,
        ],
        _ => return None,
    };
    let mut curve = [0.0; 256];
    for (out, x) in curve.iter_mut().zip(inputs()) {
        let value = if x >= d {
            (a * x + b).max(0.0).powf(power) + e
        } else {
            c * x + f
        };
        *out = if value.is_finite() {
            value
        } else {
            return None;
        };
    }
    Some(curve)
}

fn inputs() -> impl Iterator<Item = f32> {
    (0..=255_u8).map(|value| f32::from(value) / 255.0)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A profile of three colours and one curve.
    pub(crate) fn made(colours: [[f32; 3]; 3], curve: &[u8]) -> Vec<u8> {
        let mut profile = vec![0; 128];
        profile[16..24].copy_from_slice(b"RGB XYZ ");
        profile.extend(6_u32.to_be_bytes());
        let mut bodies = vec![];
        let start = 132 + 6 * 12;
        for (name, colour) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().zip(colours) {
            profile.extend(name);
            profile.extend(((start + bodies.len()) as u32).to_be_bytes());
            profile.extend(20_u32.to_be_bytes());
            bodies.extend(b"XYZ \0\0\0\0");
            for value in colour {
                bodies.extend(((value * 65_536.0) as i32).to_be_bytes());
            }
        }
        for name in [b"rTRC", b"gTRC", b"bTRC"] {
            profile.extend(name);
            profile.extend(((start + bodies.len()) as u32).to_be_bytes());
            profile.extend((curve.len() as u32).to_be_bytes());
            bodies.extend(curve);
        }
        profile.extend(bodies);
        profile
    }

    const SRGB: [[f32; 3]; 3] = [
        [0.436_1, 0.222_5, 0.013_9],
        [0.385_1, 0.716_9, 0.097_1],
        [0.143_1, 0.060_6, 0.714_1],
    ];
    pub(crate) const P3: [[f32; 3]; 3] = [
        [0.515_1, 0.241_2, -0.001_1],
        [0.292, 0.692_2, 0.041_9],
        [0.157_1, 0.066_6, 0.784_1],
    ];

    pub(crate) fn srgb_curve() -> Vec<u8> {
        let mut curve = b"para\0\0\0\0\0\x03\0\0".to_vec();
        for value in [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.040_45] {
            curve.extend(((value * 65_536.0) as i32).to_be_bytes());
        }
        curve
    }

    #[test]
    fn srgb_by_another_name_is_left_alone() {
        assert!(ToSrgb::new(&made(SRGB, &srgb_curve())).is_none());
    }

    #[test]
    fn a_wider_red_is_brought_back() {
        let to = ToSrgb::new(&made(P3, &srgb_curve())).unwrap();
        // Known values: Display P3 (200, 100, 80) is sRGB (214, 96, 73).
        for (got, want) in to.convert([200, 100, 80]).into_iter().zip([214_u8, 95, 73]) {
            assert!(got.abs_diff(want) <= 2, "{got} {want}");
        }
        // White stays white and grey grey.
        assert_eq!(to.convert([255; 3]), [255; 3]);
        for value in to.convert([128; 3]) {
            assert!(value.abs_diff(128) <= 1);
        }
    }

    #[test]
    fn a_power_and_a_list_are_the_same_curve() {
        let power = b"curv\0\0\0\0\0\0\0\x01\x02\x33".to_vec();
        let mut list = b"curv\0\0\0\0\0\0\x04\0".to_vec();
        for index in 0..1024 {
            let x = f64::from(index) / 1023.0;
            list.extend(((x.powf(2.199_218_75) * 65_535.0) as u16).to_be_bytes());
        }
        let [power, list] =
            [power, list].map(|curve| ToSrgb::new(&made(P3, &curve)).unwrap().curves[0]);
        for (a, b) in power.iter().zip(list) {
            assert!((a - b).abs() < 0.001);
        }
    }

    #[test]
    fn a_broken_profile_is_no_profile() {
        let whole = made(P3, &srgb_curve());
        for cut in 0..whole.len() {
            let _ = ToSrgb::new(&whole[..cut]);
        }
        let mut huge = whole;
        huge[136..144].fill(0xFF);
        assert!(ToSrgb::new(&huge).is_none());
    }
}
