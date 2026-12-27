//! Walking a long history in order takes git a second or more before its first commit, unless
//! the repository has a commit graph, a file of numbers that `git gc` writes. Where there is
//! none, Maia has git write one to its own cache, so the history opens at once the next time.
//! The repository itself is left as it is.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use maia_base::paths::real;
use maia_base::tool::Tool;
use maia_base::work;

use crate::git::Git;
use crate::repository::Repository;

/// A first page that took longer than this is worth a shortcut.
const SLOW: Duration = Duration::from_millis(250);
/// Repositories that have one. Each takes about 60 bytes a commit.
const MOST_KEPT: usize = 12;
/// Writing one reads every commit there is.
const PATIENCE: Duration = Duration::from_secs(600);
/// Where git looks for objects besides the repository's own folder, and for the graph there.
const ELSEWHERE: &str = "GIT_ALTERNATE_OBJECT_DIRECTORIES";

/// The commit graph that Maia keeps of one repository, there or not yet.
#[derive(Clone, Debug)]
pub(super) struct Shortcut {
    /// `None` where none is kept: the repository has its own, or there is no cache.
    folder: Option<PathBuf>,
}

impl Shortcut {
    /// The one for `repository` in `cache`.
    pub(super) fn of(repository: &Repository, cache: Option<&Path>) -> Self {
        let folder = cache.and_then(|cache| {
            let shared = real(&repository.common_folder()?).ok()?;
            let own = shared.join("objects/info");
            if own.join("commit-graph").exists() || own.join("commit-graphs").exists() {
                return None;
            }
            let name = crate::hash::name_of(shared.as_os_str().as_encoded_bytes());
            let folder = cache.join("graphs").join(name);
            // git reads a list of folders, and one with the sign in it that is between two of
            // them would be taken for several.
            let alone = std::env::join_paths([&folder]);
            alone.is_ok_and(|all| all == folder).then_some(folder)
        });
        Self { folder }
    }

    fn file(&self) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join("info/commit-graph"))
    }

    /// `git`, going by it when it is there.
    pub(super) fn taken(&self, git: Tool) -> Tool {
        match &self.folder {
            Some(folder) if self.file().is_some_and(|file| file.exists()) => {
                git.env(ELSEWHERE, folder)
            }
            _ => git,
        }
    }

    /// Has it written, or written anew, when the first page `took` long. In the background, and
    /// without a word if it fails: the history works without.
    pub(super) fn leave_behind(&self, git: &Git, took: Duration) {
        let Some(folder) = self.folder.clone().filter(|_| took > SLOW) else {
            return;
        };
        let Ok(tool) = git.read() else { return };
        work::start("git graph", move || {
            if write(tool, &folder).is_err() {
                // Half of one is no use, and git leaves none.
                let _ = fs::remove_dir_all(&folder);
            }
            if let Some(cache) = folder.parent() {
                forget_oldest(cache);
            }
        });
    }
}

fn write(git: Tool, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder.join("info"))?;
    let answer = git
        .env(ELSEWHERE, folder)
        .args(["commit-graph", "write", "--reachable", "--object-dir"])
        .arg(folder)
        .timeout(PATIENCE)
        .run()?;
    answer.or_complaint().map(drop)
}

/// Keeps the newest [`MOST_KEPT`].
fn forget_oldest(cache: &Path) {
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    let written = |folder: &Path| {
        let about = fs::metadata(folder.join("info/commit-graph"));
        about
            .and_then(|a| a.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    let mut kept: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| (written(&entry.path()), entry.path()))
        .collect();
    kept.sort_unstable();
    let extra = kept.len().saturating_sub(MOST_KEPT);
    for (_, folder) in kept.into_iter().take(extra) {
        let _ = fs::remove_dir_all(folder);
    }
}
