use rune_deflate::compress_zlib;

use super::*;
use crate::testing::{Folder, shell};

fn sample() -> PathBuf {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    assets.join("JetBrainsMono-Regular.ttf")
}

/// The font as a WOFF: each table packed where that makes it smaller.
fn as_woff(font: &[u8]) -> Vec<u8> {
    let number = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap());
    let count = usize::from(font[5]);
    let mut woff = [b"wOFF", &font[..4], &[0; 4], &[0, count as u8], &[0; 30]].concat();
    let mut body = vec![];
    for entry in (0..count).map(|index| 12 + index * 16) {
        let (start, length) = (number(entry + 8) as usize, number(entry + 12) as usize);
        let table = &font[start..start + length];
        let packed = compress_zlib(table, 6);
        let stored = if packed.len() < length {
            &packed[..]
        } else {
            table
        };
        let at = 44 + count * 20 + body.len();
        let numbers = [number(entry), at as u32, stored.len() as u32, length as u32];
        for number in numbers.into_iter().chain([number(entry + 4)]) {
            woff.extend(number.to_be_bytes());
        }
        body.extend_from_slice(stored);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    woff.extend(body);
    woff
}

#[test]
fn a_font_shows_its_names_and_samples() {
    let sheet = read(&sample(), 1.6, None).unwrap();
    assert!(
        !sheet.names.family.is_empty() && !sheet.names.style.is_empty(),
        "{:?}",
        sheet.names
    );
    assert!(sheet.names.glyphs > 10 && !sheet.names.version.starts_with("Version"));
    assert_eq!(sheet.lines.len(), SAMPLES.len());
    let (size, large) = sheet.lines.last().unwrap();
    assert!((size - 54.0).abs() < 1e-6);
    assert!(large.height as f32 >= 54.0 * 1.6 && large.width > large.height * 10);
    assert!(large.coverage.contains(&255) && large.coverage.contains(&0));
    let inked = large.coverage.iter().filter(|&&alpha| alpha > 128).count();
    let part = inked as f32 / large.coverage.len() as f32;
    assert!((0.05..0.35).contains(&part), "letters, not blocks: {part}");
    let white = large.pixels().unwrap();
    assert_eq!(white.size(), [large.width, large.height]);
}

#[test]
fn a_web_font_is_the_font_it_was_made_from() {
    let folder = Folder::new();
    let font = fs::read(sample()).unwrap();
    let woff = as_woff(&font);
    assert!(woff.len() < font.len());
    let path = folder.file("packed.woff", &woff);
    let (packed, plain) = (
        read(&path, 1.0, None).unwrap(),
        read(&sample(), 1.0, None).unwrap(),
    );
    assert_eq!(packed.names, plain.names);
    assert_eq!(packed.lines, plain.lines);
}

#[test]
fn damaged_fonts_are_refused() {
    let folder = Folder::new();
    let font = fs::read(sample()).unwrap();
    let said = |name: &str, bytes: &[u8]| read(&folder.file(name, bytes), 1.0, None).unwrap_err();
    assert_eq!(
        said("web.woff2", b"wOF2 and more"),
        "WOFF2 fonts can't be shown here"
    );
    assert_eq!(said("fake.ttf", b"not a font at all"), "Not a font");
    assert_eq!(said("cut.ttf", &font[..200]), "This font is damaged");
    let woff = as_woff(&font);
    assert_eq!(
        said("cut.woff", &woff[..woff.len() / 2]),
        "This WOFF font is damaged"
    );
    // Bytes changed anywhere: a font or an error, and no harm.
    let mut seed = 1_u32;
    for _ in 0..60 {
        let mut broken = font.clone();
        for _ in 0..20 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = seed as usize % broken.len();
            broken[at] = (seed >> 24) as u8;
        }
        let _ = read(&folder.file("broken.ttf", &broken), 0.5, None);
        let _ = tile(&folder.join("broken.ttf"), 64);
    }
}

#[test]
fn a_font_has_a_card_with_its_letters() {
    let card = tile(&sample(), 96).unwrap();
    assert_eq!(card.size(), [96, 96]);
    assert_eq!(card.at(0, 0)[3], 0, "round corners");
    assert_eq!(card.at(48, 4), [244, 241, 234, 255], "paper");
    let ink = |rows: std::ops::Range<u32>| {
        rows.flat_map(|y| (0..96).map(move |x| (x, y)))
            .filter(|&(x, y)| card.at(x, y)[0] < 128 && card.at(x, y)[3] == 255)
            .count()
    };
    assert!(ink(16..80) > 150, "the letters, {}", ink(16..80));
    assert_eq!(ink(0..8) + ink(88..96), 0, "none at the edges");
    let folder = Folder::new();
    assert_eq!(tile(&folder.file("broken.ttf", "no font"), 96), None);
}

#[test]
fn installing_copies_the_font_once_and_never_over_another() {
    let folder = Folder::new();
    let log = folder.join("log");
    folder.program("fc-cache", &format!("echo \"$*\" >> {}", shell(&log)));
    let tools = Tools::stand_ins(&folder.join("bin"));
    let fonts = folder.join("data/fonts");
    let place = fonts.join("JetBrainsMono-Regular.ttf");
    assert_eq!(install(&sample(), &fonts, &tools), Ok(Some(place.clone())));
    assert_eq!(fs::read(&place).unwrap(), fs::read(sample()).unwrap());
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        format!("{}\n", fonts.display())
    );
    assert_eq!(install(&sample(), &fonts, &tools), Ok(None), "it is there");
    assert!(read(&sample(), 1.0, Some(&fonts)).unwrap().installed);
    // Another font of that name stays.
    fs::write(&place, "another font").unwrap();
    assert!(!read(&sample(), 1.0, Some(&fonts)).unwrap().installed);
    let second = install(&sample(), &fonts, &tools).unwrap().unwrap();
    assert_ne!(second, place);
    assert_eq!(fs::read(&place).unwrap(), b"another font");
    assert_eq!(
        fs::read_dir(&fonts).unwrap().count(),
        2,
        "no parts are left"
    );
}

#[test]
fn a_sign_is_an_outline_in_the_middle_of_its_square() {
    let signs = signs(&sample(), &['H', '\u{e74d}', ' ', 'o']).unwrap();
    assert!(signs[1].is_none(), "the font has no such sign");
    assert!(signs[2].is_none(), "nothing is to be seen of it");
    let h = signs[0].as_deref().unwrap();
    assert!(h.starts_with('M') && h.ends_with('Z'), "{h}");
    let numbers: Vec<f32> = h
        .split(|letter: char| letter.is_ascii_alphabetic() || letter == ' ')
        .filter_map(|number| number.parse().ok())
        .collect();
    let (across, down): (Vec<f32>, Vec<f32>) = numbers
        .as_chunks::<2>()
        .0
        .iter()
        .map(|at| (at[0], at[1]))
        .unzip();
    let ends = |all: &[f32]| {
        let least = all.iter().copied().fold(f32::MAX, f32::min);
        [least, all.iter().copied().fold(f32::MIN, f32::max)]
    };
    let ([left, right], [top, bottom]) = (ends(&across), ends(&down));
    assert!((left + right - SIGN).abs() < SIGN * 0.02, "{left} {right}");
    assert!(
        top > 0.0 && bottom < SIGN && bottom - top > SIGN * 0.4,
        "{top} {bottom}"
    );
    assert!(signs[3].as_deref().unwrap().contains(['Q', 'C']), "round");
}
