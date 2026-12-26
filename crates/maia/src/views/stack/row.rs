//! Where the cards of a row stand.

/// The way into the box on the screen, for a card's side of 1: up and to the right.
const INWARDS: [f32; 2] = [0.738, -0.674];
/// From one card to the next, and how thick a card is, along that way.
const PITCH: f32 = 0.075;
const DEPTH: f32 = 0.03;
/// How far the card that is out has come out of the row, along its face, and how much nearer.
const OUT: f32 = 0.66;
const NEARER: f32 = 0.05;
/// How far those in front of it step back for it, and those behind.
const ROOM_BEFORE: f32 = 0.46;
const ROOM_BEHIND: f32 = 0.06;
/// How far a card rises that is pointed at.
const LIFT: f32 = 0.06;

/// The cards before and behind the one that is out that can be seen: the next ones are gone in
/// the ground.
pub const BEFORE: usize = 7;
pub const BEHIND: usize = 25;

/// The least and the most that a card measures.
const SIDES: [f32; 2] = [56.0, 460.0];

/// A row of cards in the room it has.
pub struct Row {
    /// How large a card is.
    pub side: f32,
    /// Where the upper left corner of the card that is out is.
    out: [f32; 2],
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Row {
    pub fn new([wide, high]: [f32; 2]) -> Self {
        // Half of the height leaves room for how the row rises, a third of the width for the row
        // beside the card that is out.
        let side = (high * 0.5).min(wide * 0.36);
        let side = side.clamp(SIDES[0], SIDES[1]).round();
        // A little to the right and below the middle: the row behind it goes up, and the few in
        // front stand to the left.
        let at = |room: f32, by: f32| (room * 0.5 + side * (by - 0.5)).round();
        Self {
            side,
            out: [at(wide, 0.12), at(high, 0.08)],
        }
    }

    /// The upper left corner of the card that stands `from` places from the one that is out:
    /// before it when that is negative.
    #[expect(clippy::cast_precision_loss, reason = "a few cards")]
    pub fn place(&self, from: isize) -> [f32; 2] {
        let inwards = match from {
            0 => return self.out,
            ..0 => from as f32 * PITCH - ROOM_BEFORE,
            1.. => from as f32 * PITCH + ROOM_BEHIND,
        };
        let [right, down] = INWARDS.map(|way| way * (inwards + NEARER) * self.side);
        let [x, y] = self.out;
        [(x - OUT * self.side + right).round(), (y + down).round()]
    }

    /// How far the back of a card is from its face.
    pub fn depth(&self) -> [f32; 2] {
        INWARDS.map(|way| way * DEPTH * self.side)
    }

    /// How far a card rises that is pointed at.
    pub fn lift(&self) -> f32 {
        -(LIFT * self.side).round()
    }
}

/// How far a card has sunk into the ground, from 0 to 1: those behind over a long way, the few in
/// front soon, so that they do not pile up before the one that is out.
#[expect(clippy::cast_precision_loss, reason = "a few cards")]
pub fn sunk(from: isize) -> f32 {
    if from > 0 {
        smooth((from as f32 - 10.0) / 16.0)
    } else {
        smooth((-from as f32 - 2.0) / 6.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_that_is_out_is_covered_by_none() {
        for room in [[1040.0, 520.0], [400.0, 200.0], [1600.0, 900.0]] {
            let row = Row::new(room);
            let [out, _] = row.place(0);
            let [before, _] = row.place(-1);
            assert!(before + row.side <= out, "{room:?}");
        }
    }

    #[test]
    fn a_row_goes_up_and_to_the_right_and_sinks_at_both_ends() {
        let row = Row::new([1040.0, 520.0]);
        for (near, far) in [(1, 2), (2, 9), (-3, -1)] {
            let ([ax, ay], [bx, by]) = (row.place(near), row.place(far));
            assert!(ax < bx && ay > by, "{near} {far}");
        }
        assert_eq!(sunk(0) + sunk(1) + sunk(-1), 0.0);
        let (last, first) = (BEHIND as isize, BEFORE as isize);
        assert!(sunk(last) > 0.95 && sunk(last + 1) > 0.995);
        assert!(sunk(-first) > 0.9 && sunk(-first - 1) > 0.995);
    }

    #[test]
    fn cards_fit_their_room_and_stay_large_enough_to_be_seen() {
        assert_eq!(Row::new([1040.0, 520.0]).side, 260.0);
        assert_eq!(Row::new([400.0, 520.0]).side, 144.0);
        assert_eq!(Row::new([90.0, 40.0]).side, SIDES[0]);
        assert_eq!(Row::new([4000.0, 3000.0]).side, SIDES[1]);
    }
}
