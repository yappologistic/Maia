//! Which folders are gone to most, for jumping to one by a few letters.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How often a folder was gone to, and when last, in seconds since 1970.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    /// How often.
    pub n: u32,
    /// When last.
    pub at: u64,
}

/// Folders kept; past it the least used go.
const KEPT: usize = 800;

impl Visit {
    /// How much the folder is in use: its visits, weighed by how long ago the last was, as zoxide
    /// does it so that its folders can be listed among these.
    pub fn weight(self, now: u64) -> f64 {
        let weight = match now.saturating_sub(self.at) {
            ..3_600 => 4.0,
            ..86_400 => 2.0,
            ..604_800 => 0.5,
            _ => 0.25,
        };
        f64::from(self.n) * weight
    }
}

/// Counts a visit to `folder`.
pub fn note(visits: &mut HashMap<PathBuf, Visit>, folder: &Path, now: u64) {
    let visit = visits.entry(folder.to_path_buf()).or_default();
    *visit = Visit {
        n: visit.n.saturating_add(1),
        at: now,
    };
    // Some room above, so that this is not done at every visit.
    if visits.len() > KEPT + KEPT / 4 {
        let mut all: Vec<_> = visits.drain().collect();
        // The one gone to now stays, however many weigh as much.
        let use_of = |(path, visit): &(PathBuf, Visit)| (path == folder, visit.weight(now));
        all.sort_by(|a, b| {
            let ((is_a, a), (is_b, b)) = (use_of(a), use_of(b));
            is_b.cmp(&is_a).then(b.total_cmp(&a))
        });
        visits.extend(all.into_iter().take(KEPT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_used_stay() {
        let mut visits = HashMap::new();
        for round in 0..3 {
            for n in 0..5 {
                note(&mut visits, Path::new(&format!("/often{n}")), round);
            }
        }
        for n in 0..2_000 {
            note(&mut visits, Path::new(&format!("/once{n}")), 1_000_000);
        }
        assert!(visits.len() <= KEPT + KEPT / 4);
        assert!(visits.contains_key(Path::new("/once1999")));
        note(&mut visits, Path::new("/often0"), 1_000_000);
        assert_eq!(visits[Path::new("/often0")].n, 1);
    }

    #[test]
    fn only_as_many_go_as_there_are_too_many() {
        let mut visits = HashMap::new();
        for n in 0..=KEPT + KEPT / 4 {
            note(&mut visits, Path::new(&format!("/{n}")), 0);
        }
        assert_eq!(visits.len(), KEPT, "all of them are used as little");
    }

    #[test]
    fn lately_weighs_more_than_often() {
        let (now, old) = (
            Visit {
                n: 2,
                at: 1_000_000,
            },
            Visit { n: 20, at: 0 },
        );
        assert!(now.weight(1_000_100) > old.weight(1_000_100));
    }
}
