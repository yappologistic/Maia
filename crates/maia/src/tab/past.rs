//! Where a tab has been, and what was chosen there.

use std::path::{Path, PathBuf};

use maia_fs::smart::SmartFolder;

/// A place as it was left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    /// The place.
    pub path: PathBuf,
    /// The smart folder that was shown, which looks in the place.
    pub smart: Option<SmartFolder>,
    /// Whether the files at any depth were listed.
    pub flat: bool,
    /// The item the keyboard was at.
    pub cursor: Option<PathBuf>,
    /// The item it was at when everything was let go.
    pub left: Option<PathBuf>,
    /// The items that were chosen.
    pub chosen: Vec<PathBuf>,
    /// How far down it was.
    pub scroll: f32,
}

impl Moment {
    /// `path` as nobody has seen it.
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }

    /// `path` with `item` chosen in it.
    pub fn at(path: PathBuf, item: PathBuf) -> Self {
        Self {
            path,
            chosen: vec![item.clone()],
            cursor: Some(item),
            ..Self::default()
        }
    }

    /// What `smart` finds.
    pub fn found(smart: SmartFolder) -> Self {
        Self {
            path: smart.root.clone(),
            smart: Some(smart),
            flat: true,
            ..Self::default()
        }
    }
}

/// Places kept in each direction.
const KEPT: usize = 200;

/// The way back and forward.
#[derive(Clone, Debug, Default)]
pub struct Past {
    back: Vec<Moment>,
    forward: Vec<Moment>,
}

impl Past {
    /// `left` was left for somewhere new.
    pub fn leave(&mut self, left: Moment) {
        self.forward.clear();
        self.back.push(left);
        if self.back.len() > KEPT {
            self.back.remove(0);
        }
    }

    /// The tab is at `path` because where it was going is not there. A step back to `path` would
    /// lead nowhere.
    pub fn is_back_at(&mut self, path: &Path) {
        let is_here = |last: &mut Moment| last.path == path && last.smart.is_none() && !last.flat;
        self.back.pop_if(is_here);
    }

    /// Goes back from `now`, `steps` places.
    pub fn back(&mut self, now: Moment, steps: usize) -> Option<Moment> {
        Self::go(&mut self.back, &mut self.forward, now, steps)
    }

    /// The other way.
    pub fn forward(&mut self, now: Moment, steps: usize) -> Option<Moment> {
        Self::go(&mut self.forward, &mut self.back, now, steps)
    }

    fn go(
        from: &mut Vec<Moment>,
        to: &mut Vec<Moment>,
        now: Moment,
        steps: usize,
    ) -> Option<Moment> {
        let at = from.len().checked_sub(steps.max(1))?;
        let mut taken = from.split_off(at).into_iter();
        let there = taken.next()?;
        to.push(now);
        to.extend(taken.rev());
        Some(there)
    }

    /// The places behind, the last one first.
    pub fn behind(&self) -> impl Iterator<Item = &Moment> {
        self.back.iter().rev()
    }

    /// The places ahead, the next one first.
    pub fn ahead(&self) -> impl Iterator<Item = &Moment> {
        self.forward.iter().rev()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str) -> Moment {
        Moment::new(path.into())
    }

    fn paths<'a>(moments: impl Iterator<Item = &'a Moment>) -> Vec<String> {
        moments
            .map(|moment| moment.path.display().to_string())
            .collect()
    }

    #[test]
    fn going_back_and_forward_keeps_the_whole_way() {
        let mut past = Past::default();
        for place in ["a", "b", "c"] {
            past.leave(at(place));
        }
        // Now at d. Two steps at once pass over c, which stays ahead.
        assert_eq!(past.back(at("d"), 2), Some(at("b")));
        assert_eq!(paths(past.behind()), ["a"]);
        assert_eq!(paths(past.ahead()), ["c", "d"]);
        assert_eq!(past.forward(at("b"), 2), Some(at("d")));
        assert_eq!(paths(past.behind()), ["c", "b", "a"]);
        assert_eq!(past.forward(at("d"), 1), None);
        assert_eq!(past.back(at("d"), 4), None);
        assert_eq!(paths(past.behind()), ["c", "b", "a"]);
    }

    #[test]
    fn somewhere_new_forgets_what_was_ahead() {
        let mut past = Past::default();
        past.leave(at("a"));
        past.back(at("b"), 1);
        past.leave(at("a"));
        assert_eq!(past.ahead().count(), 0);
        for n in 0..KEPT + 5 {
            past.leave(at(&n.to_string()));
        }
        assert_eq!(past.behind().count(), KEPT);
    }
}
