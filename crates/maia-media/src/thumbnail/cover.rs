//! The picture of a folder: the one it keeps for that, or four of those in it.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use maia_base::names::natural;

use crate::picture::Picture;
use crate::picture::scale::shrink;
use crate::pixels::{PIXEL, Pixels};

/// A folder of a hundred thousand files has its picture among the first few thousand or none
/// that is worth the wait.
const MOST_ENTRIES: usize = 4000;
/// Pictures tried for the four: a damaged one does not leave the folder without.
const MOST_TRIED: usize = 8;
/// Pixels left clear between the four.
const SEAM: u32 = 2;

/// Makes a square picture of `side` pixels for `folder` out of what `make` makes of the files
/// in it: its path and the largest side that is of use.
pub(crate) fn of(
    folder: &Path,
    side: u32,
    mut make: impl FnMut(&Path, u32) -> Option<Picture>,
) -> Option<Picture> {
    let found = look(folder)?;
    let whole = |pixels: Pixels| Picture {
        size: pixels.size(),
        pixels,
    };
    let alone = match found.as_slice() {
        [(Rank::Cover(_), path), ..] => Some(path),
        [(_, path), rest @ ..] if rest.len() < 3 => Some(path),
        _ => None,
    };
    if let Some(path) = alone {
        return square(&make(path, side)?.pixels, side).map(whole);
    }
    let cell = (side.saturating_sub(SEAM) / 2).max(8);
    let mut four = found
        .iter()
        .take(MOST_TRIED)
        .filter_map(|(_, path)| square(&make(path, cell.max(64))?.pixels, cell));
    let four = [four.next()?, four.next()?, four.next()?, four.next()?];
    together(&four, cell).map(whole)
}

/// How good a file is as the picture of its folder.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// Named to be one. The lower the better.
    Cover(u8),
    Any,
}

impl Rank {
    fn of(stem: &str) -> Self {
        match stem {
            "cover" => Self::Cover(0),
            "folder" => Self::Cover(1),
            "front" => Self::Cover(2),
            "album" | "albumart" => Self::Cover(3),
            stem if stem.starts_with("albumart") => Self::Cover(4),
            _ => Self::Any,
        }
    }
}

/// The pictures in a folder, the best for its cover first, then as a person would count them.
fn look(folder: &Path) -> Option<Vec<(Rank, PathBuf)>> {
    let mut found = vec![];
    for entry in fs::read_dir(folder).ok()?.flatten().take(MOST_ENTRIES) {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let known = Path::new(&name)
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|end| matches!(end, "jpg" | "jpeg" | "png" | "webp"));
        if known && !name.starts_with('.') && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let stem = name.rsplit_once('.').map_or("", |(stem, _)| stem);
            found.push((Rank::of(stem), name, entry.path()));
        }
    }
    found.sort_by(|(a, one, _), (b, two, _)| {
        a.cmp(b)
            .then_with(|| natural(one.as_bytes(), two.as_bytes()))
    });
    let paths = found.into_iter().map(|(rank, _, path)| (rank, path));
    Some(paths.collect())
}

/// The middle of a picture as a square of `side` pixels.
fn square(pixels: &Pixels, side: u32) -> Option<Pixels> {
    let [width, height] = pixels.size();
    let middle = width.min(height);
    let (left, top) = ((width - middle) / 2, (height - middle) / 2);
    let (from, count) = (left as usize * PIXEL, middle as usize * PIXEL);
    let mut rgba = Vec::with_capacity(middle as usize * count);
    for row in pixels.rows().skip(top as usize).take(middle as usize) {
        rgba.extend_from_slice(row.get(from..from + count)?);
    }
    if middle > side {
        (rgba, _) = shrink(rgba, [middle, middle], side);
        return Pixels::new(side, side, rgba);
    }
    // One smaller than the square grows by whole pixels: that keeps an icon crisp.
    let grown = |at: u32| (u64::from(at) * u64::from(middle) / u64::from(side)) as usize;
    let small = rgba.as_chunks::<PIXEL>().0;
    let large: Vec<u8> = (0..side)
        .flat_map(|y| (0..side).map(move |x| grown(y) * middle as usize + grown(x)))
        .filter_map(|index| small.get(index))
        .flatten()
        .copied()
        .collect();
    Pixels::new(side, side, large)
}

/// Four squares of `cell` pixels as one.
fn together(four: &[Pixels; 4], cell: u32) -> Option<Pixels> {
    let side = 2 * cell + SEAM;
    let mut rgba = Vec::with_capacity(side as usize * side as usize * PIXEL);
    let clear = [0; SEAM as usize * PIXEL];
    let [a, b, c, d] = four;
    let two = |left: &Pixels, right: &Pixels, rgba: &mut Vec<u8>| {
        for (left, right) in left.rows().zip(right.rows()) {
            rgba.extend_from_slice(left);
            rgba.extend_from_slice(&clear);
            rgba.extend_from_slice(right);
        }
    };
    two(a, b, &mut rgba);
    rgba.resize(rgba.len() + (side * SEAM) as usize * PIXEL, 0);
    two(c, d, &mut rgba);
    Pixels::new(side, side, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Folder, plain};

    const RED: [u8; 4] = [255, 0, 0, 255];

    /// Pictures of 40 × 20 in a colour that the name begins with.
    fn make(path: &Path, _: u32) -> Option<Picture> {
        let colour = match path.file_name()?.to_str()?.as_bytes()[0] {
            b'x' => return None,
            first => [first, 0, 0, 255],
        };
        let mut pixels = plain(40, 20, colour);
        // Its ends, which a square leaves out.
        let mut rgba = pixels.rgba().to_vec();
        for row in rgba.chunks_mut(160) {
            row[..40].fill(9);
            row[120..].fill(9);
        }
        pixels = Pixels::new(40, 20, rgba)?;
        Some(Picture {
            size: pixels.size(),
            pixels,
        })
    }

    #[test]
    fn a_folder_shows_the_picture_it_keeps_for_that() {
        let folder = Folder::new();
        for name in [
            "1.jpg",
            "2.jpg",
            "3.jpg",
            "4.jpg",
            "Folder.PNG",
            "cover.webp",
        ] {
            folder.file(name, "");
        }
        folder.file("aa/cover.jpg", "");
        let cover = of(&folder, 10, make).unwrap();
        assert_eq!(cover.pixels, plain(10, 10, [b'c', 0, 0, 255]));
        fs::remove_file(folder.join("cover.webp")).unwrap();
        assert_eq!(of(&folder, 10, make).unwrap().pixels.at(0, 0)[0], b'F');
    }

    #[test]
    fn four_pictures_stand_in_a_square_and_fewer_give_the_first() {
        let folder = Folder::new();
        for name in ["b10.jpg", "b9.png", "a.jpg", ".hidden.jpg", "notes.txt"] {
            folder.file(name, "");
        }
        let one = of(&folder, 30, make).unwrap();
        assert_eq!(one.pixels, plain(30, 30, [b'a', 0, 0, 255]));
        // One that cannot be read is passed over.
        folder.file("d.jpg", "");
        folder.file("aax.jpg", "");
        folder.file("c.jpg", "");
        fs::rename(folder.join("aax.jpg"), folder.join("x.jpg")).unwrap();
        let four = of(&folder, 30, make).unwrap().pixels;
        assert_eq!(four.size(), [30, 30]);
        let at = [(0, 0), (29, 0), (0, 29), (29, 29)].map(|(x, y)| four.at(x, y)[0]);
        assert_eq!(at, [b'a', b'b', b'b', b'c']);
        assert_eq!((four.at(14, 3), four.at(3, 15)), ([0; 4], [0; 4]));
        assert_eq!(of(&folder.join("none"), 30, make), None);
    }

    #[test]
    fn a_small_picture_grows_by_whole_pixels() {
        let two = Pixels::new(2, 2, [RED, [0; 4], [0; 4], RED].concat()).unwrap();
        let large = square(&two, 5).unwrap();
        assert_eq!(large.at(2, 2), RED);
        assert_eq!(large.at(3, 2), [0; 4]);
        assert_eq!(large.at(4, 4), RED);
    }
}
