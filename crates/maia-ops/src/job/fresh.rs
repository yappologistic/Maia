//! What a job has put somewhere, so that nothing it brings later takes the place of that.

use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;

use crate::place::{folded, has_no_case, is_spelled_otherwise};

/// Two numbers for each path that something came to.
#[derive(Debug, Default)]
pub(super) struct Fresh {
    hash: RandomState,
    paths: HashSet<u64>,
    /// The same as a disk that knows no case has them.
    folded: HashSet<u64>,
}

impl Fresh {
    pub(super) fn add(&mut self, path: &Path) {
        self.paths.insert(self.hash.hash_one(path.as_os_str()));
        self.folded.insert(self.folded(path));
    }

    /// Whether what is at `path` came there with this job, by itself or in a folder that did.
    pub(super) fn has(&self, path: &Path) -> bool {
        path.ancestors().any(|at| {
            self.paths.contains(&self.hash.hash_one(at.as_os_str()))
                || self.folded.contains(&self.folded(at))
                    // Any part of it may be what differs. What replaced something has the spelling
                    // of that.
                    && (at.ancestors().any(is_spelled_otherwise) || has_no_case(at))
        })
    }

    fn folded(&self, path: &Path) -> u64 {
        let parts = path.iter().map(folded).collect::<Vec<_>>();
        self.hash.hash_one(parts)
    }
}
