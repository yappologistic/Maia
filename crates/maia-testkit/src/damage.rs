//! Files as they are after a bad disk, a cut line or a hostile hand.

use crate::Dice;

impl Dice {
    /// `whole` with a few things wrong: bytes that are others, a piece that is gone, there twice or
    /// somewhere else, numbers that are as large as they can be, or an end that comes too soon.
    pub fn damaged(&mut self, whole: &[u8]) -> Vec<u8> {
        let mut made = whole.to_vec();
        for _ in 0..=self.below(4) {
            if made.is_empty() {
                return self.bytes(40);
            }
            let from = self.below(made.len());
            let to = (from + 1 + self.below(24)).min(made.len());
            match self.below(8) {
                0 => {
                    let bit = 1 << self.below(8);
                    made.iter_mut().skip(from).take(1).for_each(|it| *it ^= bit);
                }
                1 => made.truncate(from),
                2 => drop(made.drain(from..to)),
                3 => {
                    let piece: Vec<u8> = made.iter().copied().take(to).skip(from).collect();
                    let times = 1 + self.below(40);
                    made.splice(from..from, piece.repeat(times));
                }
                4 => {
                    let with = *self.one_of(&[0xff, 0x7f, 0x80, 0x00]);
                    made.iter_mut()
                        .take(to)
                        .skip(from)
                        .take(8)
                        .for_each(|it| *it = with);
                }
                5 => {
                    let piece: Vec<u8> = made.drain(from..to).collect();
                    let at = self.below(made.len() + 1);
                    made.splice(at..at, piece);
                }
                6 => {
                    let digits = *self.one_of(&["99999999999999999999", "-1", "0", "1e999"]);
                    made.splice(from..from, digits.bytes());
                }
                _ => {
                    let new = self.bytes(12);
                    made.splice(from..to, new);
                }
            }
        }
        made
    }
}
