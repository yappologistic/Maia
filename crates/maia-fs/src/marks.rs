//! A set of item numbers, one bit each: a million items selected take 125 KB.

/// A set of small numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    words: Vec<u64>,
    count: usize,
}

impl Marks {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every number below `end`.
    pub fn up_to(end: u32) -> Self {
        (0..end).collect()
    }

    fn at(id: u32) -> (usize, u64) {
        (id as usize / 64, 1 << (id % 64))
    }

    /// Whether `id` is in the set.
    pub fn has(&self, id: u32) -> bool {
        let (word, bit) = Self::at(id);
        self.words.get(word).is_some_and(|word| word & bit != 0)
    }

    /// Adds `id`; true when it was not there.
    pub fn add(&mut self, id: u32) -> bool {
        let (word, bit) = Self::at(id);
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        let Some(word) = self.words.get_mut(word) else {
            return false;
        };
        let new = *word & bit == 0;
        *word |= bit;
        self.count += usize::from(new);
        new
    }

    /// Takes `id` out; true when it was there.
    pub fn remove(&mut self, id: u32) -> bool {
        let (word, bit) = Self::at(id);
        let Some(word) = self.words.get_mut(word) else {
            return false;
        };
        let had = *word & bit != 0;
        *word &= !bit;
        self.count -= usize::from(had);
        had
    }

    /// Puts `id` in or takes it out.
    pub fn set(&mut self, id: u32, on: bool) {
        if on {
            self.add(id);
        } else {
            self.remove(id);
        }
    }

    /// Empties the set and keeps its memory.
    pub fn clear(&mut self) {
        self.words.clear();
        self.count = 0;
    }

    /// How many are in it.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The numbers in it, smallest first.
    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.words.iter().enumerate().flat_map(|(at, &word)| {
            let mut left = word;
            std::iter::from_fn(move || {
                let bit = left.trailing_zeros();
                (bit < 64).then(|| {
                    left &= left - 1;
                    at as u32 * 64 + bit
                })
            })
        })
    }
}

impl FromIterator<u32> for Marks {
    fn from_iter<I: IntoIterator<Item = u32>>(ids: I) -> Self {
        let mut marks = Self::new();
        marks.extend(ids);
        marks
    }
}

impl Extend<u32> for Marks {
    fn extend<I: IntoIterator<Item = u32>>(&mut self, ids: I) {
        for id in ids {
            self.add(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_what_it_holds() {
        let mut marks: Marks = [3, 64, 200, 3].into_iter().collect();
        assert_eq!(
            (marks.len(), marks.iter().collect::<Vec<_>>()),
            (3, vec![3, 64, 200])
        );
        assert!(marks.remove(64) && !marks.remove(64) && !marks.remove(9_999));
        assert!(marks.has(200) && !marks.has(64) && !marks.has(9_999));
        assert_eq!(marks.len(), 2);
        assert_eq!(Marks::up_to(130).iter().count(), 130);
    }
}
