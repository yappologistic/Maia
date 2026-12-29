//! Icons that were drawn for a few sizes only: which of them is shown in a square, and whether as it
//! is. One that is made a little smaller to fit is blurred, so one that nearly fills its square is
//! better left as large as it is.
//!
//! What fetches an icon and what draws it both ask here, or one would fetch what the other has no
//! use for.

/// The share of its square that an icon has to fill to be left as large as it is.
const NEARLY: f32 = 0.85;

/// Whether an icon of `side` pixels is shown pixel for pixel in a square of `room` pixels.
pub fn fills(side: f32, room: f32) -> bool {
    side <= room && side >= room * NEARLY
}

/// Which of `sizes`, from the smallest up, is shown in a square of `room` pixels: one that
/// [`fills`] it, else the next larger one.
pub fn best(sizes: &[u32], room: u32) -> Option<usize> {
    let enough = |size: &u32| *size >= room;
    sizes
        .iter()
        .rposition(|size| fills(*size as f32, room as f32))
        .or_else(|| sizes.iter().position(enough))
        .or_else(|| sizes.len().checked_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_that_is_there_is_taken_before_one_that_is_made_to_fit() {
        let sizes = [16, 32, 48, 256];
        for (room, size) in [
            (18, 16),
            (20, 32),
            (27, 32),
            (36, 32),
            (40, 48),
            (54, 48),
            (96, 256),
            (400, 256),
        ] {
            let taken = best(&sizes, room).and_then(|at| sizes.get(at));
            assert_eq!(taken, Some(&size), "{room}");
        }
        assert_eq!(best(&[], 16), None);
    }
}
