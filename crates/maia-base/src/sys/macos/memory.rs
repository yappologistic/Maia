//! What the program may take of the computer. The allocator of the system needs no tuning.

use rustix::process::{Resource, getrlimit, setrlimit};

/// A program that the Finder starts may have 256 files open, which copies, terminals and searches
/// use up when there are a few of each. What Maia starts may have as many as Maia.
const FILES: u64 = 4_096;

/// Sets it up. Call it once, before any thread starts.
pub fn tune() {
    let mut files = getrlimit(Resource::Nofile);
    let most = files.maximum.map_or(FILES, |most| most.min(FILES));
    if files.current.is_some_and(|now| now < most) {
        files.current = Some(most);
        // Without it there are as many as before.
        let _ = setrlimit(Resource::Nofile, files);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_room_for_many_files() {
        tune();
        let files = getrlimit(Resource::Nofile);
        assert!(files.current.is_none_or(|now| now >= 1_024), "{files:?}");
    }
}
