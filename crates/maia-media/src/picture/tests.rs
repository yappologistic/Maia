use super::profile::tests::{P3, made, srgb_curve};
use super::*;
use crate::testing::{Folder, sample};
use std::time::{Duration, Instant};

/// What the samples show at a place: red grows to the right and green downwards.
fn expected(x: u32, y: u32, [width, height]: [u32; 2], blue: u8) -> [f64; 3] {
    let along = |at: u32, side: u32| (f64::from(at) + 0.5) / f64::from(side) * 255.0;
    [along(x, width), along(y, height), f64::from(blue)]
}

fn assert_sample(pixels: &Pixels, blue: u8, near: f64, name: &str) {
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            let got = pixels.at(x, y);
            let want = expected(x, y, pixels.size(), blue);
            for (got, want) in got.into_iter().zip(want) {
                let apart = (f64::from(got) - want).abs();
                assert!(apart <= near, "{name} at {x},{y}: {got} is not {want:.0}");
            }
            assert_eq!(got[3], 255);
        }
    }
}

#[test]
fn every_kind_of_file_is_read_at_every_scale() {
    for (name, near) in [
        ("full-colour.jpg", 6.0),
        ("half-colour.jpg", 8.0),
        ("progressive.jpg", 8.0),
        ("restarts.jpg", 8.0),
        ("inks.jpg", 8.0),
        ("photo.webp", 12.0),
        ("exact.webp", 3.0),
    ] {
        let bytes = sample(name);
        for (most, size) in [
            (1000, [96, 64]),
            (50, [50, 33]),
            (48, [48, 32]),
            (24, [24, 16]),
            (12, [12, 8]),
        ] {
            let picture = decode(&bytes, most).unwrap_or_else(|| panic!("{name} at {most}"));
            assert_eq!(picture.size, [96, 64], "{name} says its own size");
            assert_eq!(picture.pixels.size(), size, "{name} at {most}");
            assert_sample(&picture.pixels, 64, near, name);
        }
    }
    let passes = decode(&sample("passes.png"), 1000).unwrap();
    assert_eq!(passes.size, [24, 16]);
    assert_sample(&passes.pixels, 64, 9.0, "passes.png");
}

#[test]
fn a_grey_picture_has_three_equal_colours() {
    let grey = decode(&sample("grey.jpg"), 32).unwrap().pixels;
    for x in 0..grey.width() {
        let [red, green, blue, _] = grey.at(x, 5);
        assert!(red == green && green == blue);
        let want = (f64::from(x) + 0.5) * 8.0;
        assert!((f64::from(red) - want).abs() < 8.0);
    }
}

#[test]
fn a_lying_photo_stands_up_and_its_small_picture_serves_small_sizes() {
    let folder = Folder::new();
    let path = folder.file("camera.jpg", sample("camera.jpg"));
    let shown = load(&path, 1000).unwrap();
    assert_eq!((shown.size, shown.pixels.size()), ([64, 96], [64, 96]));
    // Turned right: what was at the left is at the top, what was at the bottom at the left.
    let [red, green, blue, _] = shown.pixels.at(2, 93);
    assert!(
        red > 240 && green > 235 && blue.abs_diff(64) < 8,
        "{red} {green} {blue}"
    );
    // The small picture inside has another blue. It is taken when it is large enough.
    for (most, blue) in [(24, 192), (16, 192), (25, 64), (48, 64)] {
        let small = load(&path, most).unwrap();
        assert_eq!(small.size, [64, 96]);
        assert_eq!(small.pixels.height(), most);
        assert!(small.pixels.at(8, 8)[2].abs_diff(blue) < 12, "at {most}");
    }
    // The photo was cut since, and the small picture shows what it was before.
    let mut cut = sample("camera.jpg");
    let frame = cut
        .windows(5)
        .rposition(|start| start == [0xFF, 0xC0, 0, 17, 8]);
    cut[frame.unwrap() + 6] = 48;
    let path = folder.file("cut.jpg", cut);
    let small = load(&path, 24).unwrap();
    assert_eq!((small.size, small.pixels.size()), ([48, 96], [12, 24]));
    assert!(small.pixels.at(6, 8)[2].abs_diff(64) < 12);
}

#[test]
fn colours_are_shown_as_the_profile_of_the_picture_means_them() {
    let plain = sample("full-colour.jpg");
    let profile = made(P3, &srgb_curve());
    let mut wide = plain[..2].to_vec();
    wide.extend([0xFF, 0xE2]);
    wide.extend((profile.len() as u16 + 16).to_be_bytes());
    wide.extend(b"ICC_PROFILE\0\x01\x01");
    wide.extend(profile);
    wide.extend(&plain[2..]);
    let [plain, wide] = [plain, wide].map(|bytes| decode(&bytes, 1000).unwrap().pixels);
    let (plain, wide) = (plain.at(70, 20), wide.at(70, 20));
    // The red of the wider colours is redder than the same number here.
    assert!(wide[0] > plain[0] + 5, "{plain:?} {wide:?}");
}

#[test]
fn a_file_that_breaks_off_is_shown_as_far_as_it_goes() {
    for name in ["full-colour.jpg", "restarts.jpg"] {
        let mut bytes = sample(name);
        bytes.truncate(bytes.len() * 3 / 4);
        let part = decode(&bytes, 96).unwrap().pixels;
        let [red, green, ..] = part.at(90, 10);
        assert!(red > 230 && green < 60, "{name}: the top is there");
        assert_eq!(
            part.at(90, 62)[..3],
            [128; 3],
            "{name}: the bottom never came"
        );
    }
}

#[test]
fn damage_anywhere_is_no_reason_to_fall_over() {
    let names = [
        "full-colour.jpg",
        "progressive.jpg",
        "restarts.jpg",
        "camera.jpg",
        "photo.webp",
        "exact.webp",
        "passes.png",
        "moving.gif",
        "moving.png",
        "moving.webp",
    ];
    let mut seed = 11_u32;
    let mut next = |most: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as usize % most
    };
    for name in names {
        let whole = sample(name);
        for cut in (0..whole.len()).step_by(7) {
            let _ = decode(&whole[..cut], 40);
        }
        for _ in 0..120 {
            let mut bytes = whole.clone();
            for _ in 0..=next(3) {
                let at = next(bytes.len());
                bytes[at] = next(256) as u8;
            }
            // What a changed header asks for is refused or small.
            if size(&bytes).is_some_and(|[w, h]| u64::from(w) * u64::from(h) < 4_000_000) {
                let _ = decode(&bytes, 40);
            }
        }
    }
}

#[test]
fn a_picture_beyond_reason_is_refused_by_its_header() {
    let begun = Instant::now();
    let mut gif = b"GIF89a\xff\xff\xff\xff\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    gif.extend(b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3b");
    let mut jpeg = sample("full-colour.jpg");
    let frame = jpeg.windows(2).position(|two| two == [0xFF, 0xC0]).unwrap();
    jpeg[frame + 5..frame + 9].fill(0xFF);
    let mut png = sample("passes.png");
    png[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
    let mut largest = png.clone();
    largest[16..24].copy_from_slice(&[0x80, 0, 0, 0, 0x80, 0, 0, 0]);
    let bmp_of_much = bmp([32_000, 32_000], 24, &[], &[]);
    for bytes in [gif, jpeg, png, largest, bmp_of_much] {
        assert!(size(&bytes).is_some());
        assert_eq!(decode(&bytes, 64), None);
    }
    // Small ones that lie about their palette or have nothing behind the header.
    let mut palette = bmp([1, 1], 8, &[[1, 2, 3, 0]], &[0; 4]);
    palette[46..50].fill(0xFF);
    assert_eq!(
        decode(&palette, 64).unwrap().pixels.at(0, 0),
        [3, 2, 1, 255]
    );
    assert_eq!(decode(&bmp([9_000, 9_000], 24, &[], &[]), 64), None);
    assert!(begun.elapsed() < Duration::from_secs(2));
}

/// A BMP file with the usual header.
fn bmp([width, height]: [i32; 2], depth: u16, palette: &[[u8; 4]], pixels: &[u8]) -> Vec<u8> {
    let mut bytes = b"BM\0\0\0\0\0\0\0\0".to_vec();
    bytes.extend((54 + palette.len() as u32 * 4).to_le_bytes());
    bytes.extend(40_u32.to_le_bytes());
    bytes.extend(width.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(depth.to_le_bytes());
    bytes.extend([0; 16]);
    bytes.extend((palette.len() as u32).to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend(palette.concat());
    bytes.extend(pixels);
    bytes
}

fn colours(bytes: &[u8]) -> Vec<[u8; 4]> {
    let pixels = decode(bytes, 64).unwrap().pixels;
    let (four, _) = pixels.rgba().as_chunks::<4>();
    four.to_vec()
}

#[test]
fn bmp_of_each_depth() {
    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const WHITE: [u8; 4] = [255; 4];
    // Rows from the bottom, each filled up to four bytes.
    let rows = [255, 0, 0, 255, 255, 255, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0];
    assert_eq!(
        colours(&bmp([2, 2], 24, &[], &rows)),
        [RED, GREEN, BLUE, WHITE]
    );
    // A height below zero: rows from the top.
    assert_eq!(
        colours(&bmp([2, -2], 24, &[], &rows)),
        [BLUE, WHITE, RED, GREEN]
    );
    let palette = [[0, 0, 255, 0], [0, 255, 0, 0], [255, 0, 0, 0]];
    assert_eq!(
        colours(&bmp([3, 1], 8, &palette, &[2, 0, 1, 0])),
        [BLUE, RED, GREEN]
    );
    assert_eq!(
        colours(&bmp([3, 1], 4, &palette, &[0x20, 0x10, 0, 0])),
        [BLUE, RED, GREEN]
    );
    assert_eq!(
        colours(&bmp([2, 1], 1, &palette, &[0x40, 0, 0, 0])),
        [RED, GREEN]
    );
    assert_eq!(
        colours(&bmp([2, 1], 16, &[], &[0, 0x7C, 0xE0, 0x03])),
        [RED, GREEN]
    );
    // Alpha that is zero everywhere means none; otherwise it counts.
    let none = [0, 0, 255, 0, 0, 255, 0, 0];
    assert_eq!(colours(&bmp([2, 1], 32, &[], &none)), [RED, GREEN]);
    let some = [0, 0, 255, 0, 0, 255, 0, 255];
    assert_eq!(
        colours(&bmp([2, 1], 32, &[], &some)),
        [[255, 0, 0, 0], GREEN]
    );
}

#[test]
fn an_icon_file_gives_its_largest_picture() {
    let icon = |side: i32, colour: [u8; 3], mask: u8| {
        // Twice as high as it is, for the mask behind the pixels.
        let mut bytes = bmp([side, side * 2], 24, &[], &[]).split_off(14);
        let row = (side as usize * 3).div_ceil(4) * 4;
        for _ in 0..side {
            let mut line = colour.repeat(side as usize);
            line.resize(row, 0);
            bytes.extend(line);
        }
        bytes.extend([mask, 0, 0, 0].repeat(side as usize));
        bytes
    };
    let (small, large) = (icon(2, [9; 3], 0), icon(4, [30, 20, 10], 0x80));
    let png = sample("passes.png");
    let file = |pictures: &[(u8, &[u8])]| {
        let mut bytes = vec![0, 0, 1, 0, pictures.len() as u8, 0];
        let mut start = 6 + 16 * pictures.len();
        for (side, picture) in pictures {
            bytes.extend([*side, *side, 0, 0, 1, 0, 24, 0]);
            bytes.extend((picture.len() as u32).to_le_bytes());
            bytes.extend((start as u32).to_le_bytes());
            start += picture.len();
        }
        for (_, picture) in pictures {
            bytes.extend(*picture);
        }
        bytes
    };
    let shown = decode(&file(&[(2, &small), (4, &large)]), 64)
        .unwrap()
        .pixels;
    assert_eq!(shown.size(), [4, 4]);
    assert_eq!(
        [shown.at(0, 0), shown.at(1, 0)],
        [[0; 4], [10, 20, 30, 255]]
    );
    // Written as zero, a side is 256, which is where a PNG is used.
    let shown = decode(&file(&[(0, &png), (4, &large)]), 64).unwrap().pixels;
    assert_eq!(shown.size(), [24, 16]);
    assert!(decode(&file(&[]), 64).is_none());
}

#[test]
fn plain_formats_of_tools() {
    let (raw, rest) = pnm::decode(b"P6 # made here\n2 1\n255\nabcdefREST", 9).unwrap();
    assert_eq!(
        (raw.size, raw.rgba.as_slice()),
        ([2, 1], &b"abc\xffdef\xff"[..])
    );
    assert_eq!(rest, b"REST");
    let grey =
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 2\nMAXVAL 255\nTUPLTYPE GRAYSCALE_ALPHA\nENDHDR\n\x40\x80";
    assert_eq!(
        pnm::decode(grey, 9).unwrap().0.rgba,
        [0x40, 0x40, 0x40, 0x80]
    );
    assert!(
        pnm::decode(b"P6 2 2 255\nabc", 9).is_none(),
        "pixels are missing"
    );
    assert!(pnm::decode(b"P6 99999999 99999999 255\n", 9).is_none());
}

#[test]
fn a_drawing_is_drawn_as_large_as_asked_and_says_its_own_size() {
    let folder = Folder::new();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
        <rect width="10" height="10" fill="currentColor"/>
        <rect x="10" width="10" height="10" fill="blue"/></svg>"#;
    let path = folder.file("drawing.svg", svg);
    let drawn = load_drawing(&path, 200).unwrap();
    assert_eq!((drawn.size, drawn.pixels.size()), ([20, 10], [200, 100]));
    assert_eq!(drawn.pixels.at(150, 50), [0, 0, 255, 255]);
    let tinted = draw(svg.as_bytes(), 20, [1, 2, 3]).unwrap();
    assert_eq!(tinted.pixels.at(5, 5), [1, 2, 3, 255]);
    assert!(draw(b"<svg", 20, [0; 3]).is_none());
}

#[test]
fn only_plain_files_are_read() {
    let folder = Folder::new();
    assert!(load(&folder, 64).is_none());
    assert!(load(&folder.join("missing.png"), 64).is_none());
    assert!(load(&folder.file("junk.png", "not a picture"), 64).is_none());
    // A pipe would block a worker for good.
    let pipe = folder.join("pipe.png");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &pipe,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        0,
    )
    .unwrap();
    assert!(load(&pipe, 64).is_none());
}
