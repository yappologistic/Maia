//! Turning a picture the way its EXIF says.

use crate::exif::Turn;
use crate::pixels::PIXEL;

/// `rgba` of `size`, turned, with its new size.
pub(crate) fn turn(rgba: Vec<u8>, size: [u32; 2], turn: Turn) -> (Vec<u8>, [u32; 2]) {
    let [width, height] = size.map(|side| side as usize);
    let (pixels, _) = rgba.as_chunks::<PIXEL>();
    // Where the result's first pixel comes from, and how far apart its neighbours to the right
    // and below are in the source.
    let (last_x, last_y) = (width - 1, (height - 1) * width);
    let (first, right, below, across) = match turn {
        Turn::Upright => return (rgba, size),
        Turn::Mirrored => (last_x, -1, width as isize, width),
        Turn::HalfTurn => (last_y + last_x, -1, -(width as isize), width),
        Turn::Flipped => (last_y, 1, -(width as isize), width),
        Turn::Transposed => (0, width as isize, 1, height),
        Turn::Right => (last_y, -(width as isize), 1, height),
        Turn::Transversed => (last_y + last_x, -(width as isize), -1, height),
        Turn::Left => (last_x, width as isize, -1, height),
    };
    let mut out = Vec::with_capacity(rgba.len());
    let mut line = first as isize;
    for _ in 0..pixels.len() / across.max(1) {
        let mut at = line;
        for _ in 0..across {
            let pixel = pixels.get(at as usize).copied().unwrap_or_default();
            out.extend_from_slice(&pixel);
            at += right;
        }
        line += below;
    }
    (out, turn.size(size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_number_turns_as_the_standard_says() {
        // Two rows of three: A B C / D E F.
        let stored: Vec<u8> = b"ABCDEF".iter().flat_map(|&letter| [letter; 4]).collect();
        let want: [(u16, &[u8; 6]); 8] = [
            (1, b"ABCDEF"),
            (2, b"CBAFED"),
            (3, b"FEDCBA"),
            (4, b"DEFABC"),
            (5, b"ADBECF"),
            (6, b"DAEBFC"),
            (7, b"FCEBDA"),
            (8, b"CFBEAD"),
        ];
        for (number, letters) in want {
            let way = Turn::from_number(number);
            let (out, size) = turn(stored.clone(), [3, 2], way);
            assert_eq!(size, if number > 4 { [2, 3] } else { [3, 2] });
            let got: Vec<u8> = out.iter().step_by(4).copied().collect();
            assert_eq!(got, letters, "orientation {number}");
        }
    }
}
