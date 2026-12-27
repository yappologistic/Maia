//! A fast hash of contents, to tell which files may be alike. It decides nothing by itself:
//! before a copy is given up, its bytes are compared.

use std::hash::{BuildHasher, RandomState};

/// Bytes taken in at a time.
const STRIPE: usize = 64;

/// Different on every run, so that no one can make files that only look alike.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Key([u64; 8]);

impl Key {
    pub(crate) fn new() -> Self {
        // The standard library's own random keys, stretched.
        let random = RandomState::new();
        Self(std::array::from_fn(|n| random.hash_one(n)))
    }
}

/// Mixes two numbers into one that depends on every bit of both.
fn fold(a: u64, b: u64) -> u64 {
    let wide = u128::from(a) * u128::from(b);
    wide as u64 ^ (wide >> 64) as u64
}

/// A hash being made. Pieces have to be whole multiples of [`STRIPE`], but for the last.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hash {
    key: Key,
    lanes: [u64; 4],
    length: u64,
}

impl Hash {
    pub(crate) fn new(key: Key) -> Self {
        let [a, b, c, d, ..] = key.0;
        Self {
            key,
            lanes: [a, b, c, d],
            length: 0,
        }
    }

    /// Takes in more bytes.
    pub(crate) fn add(&mut self, bytes: &[u8]) {
        self.length += bytes.len() as u64;
        let (stripes, rest) = bytes.as_chunks::<STRIPE>();
        for stripe in stripes {
            self.stripe(stripe);
        }
        if !rest.is_empty() {
            // Its length is in the end result, so the zeros behind it are not taken for its own.
            let mut last = [0; STRIPE];
            for (to, from) in last.iter_mut().zip(rest) {
                *to = *from;
            }
            self.stripe(&last);
        }
    }

    fn stripe(&mut self, stripe: &[u8; STRIPE]) {
        let (pairs, _) = stripe.as_chunks::<16>();
        let [_, _, _, _, keys @ ..] = self.key.0;
        for ((lane, pair), key) in self.lanes.iter_mut().zip(pairs).zip(keys) {
            let wide = u128::from_le_bytes(*pair);
            *lane = fold(wide as u64 ^ key, (wide >> 64) as u64 ^ *lane);
        }
    }

    /// The hash of everything taken in.
    pub(crate) fn finish(self) -> u128 {
        let [a, b, c, d] = self.lanes;
        let [_, _, _, _, keys @ ..] = self.key.0;
        let mix = |lanes: [u64; 4]| {
            let mut lanes = lanes.into_iter().zip(keys).map(|(lane, key)| lane ^ key);
            let mut next = || lanes.next().unwrap_or_default();
            let first = fold(next(), next() ^ self.length);
            first.wrapping_add(fold(next(), next()))
        };
        let high = mix([a, b.rotate_left(17), c, d]);
        let low = mix([d, a.rotate_left(29), b, c]);
        u128::from(high) << 64 | u128::from(low)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn hash(key: Key, bytes: &[u8]) -> u128 {
        let mut hash = Hash::new(key);
        hash.add(bytes);
        hash.finish()
    }

    #[test]
    fn a_change_anywhere_changes_it() {
        let key = Key::new();
        let text = vec![0_u8; 300];
        let mut seen = HashSet::from([hash(key, &text)]);
        for at in 0..text.len() {
            for bit in [1, 128] {
                let mut other = text.clone();
                other[at] ^= bit;
                assert!(seen.insert(hash(key, &other)), "byte {at}");
            }
        }
        for length in 0..300 {
            assert!(seen.insert(hash(key, &text[..length])), "length {length}");
        }
        assert_ne!(hash(Key::new(), &text), hash(key, &text));
    }

    #[test]
    fn pieces_give_what_the_whole_gives() {
        let key = Key::new();
        let text: Vec<u8> = (0..1000_u32).map(|n| (n * 7 % 256) as u8).collect();
        let mut pieces = Hash::new(key);
        for piece in text.chunks(128) {
            pieces.add(piece);
        }
        assert_eq!(pieces.finish(), hash(key, &text));
    }
}
