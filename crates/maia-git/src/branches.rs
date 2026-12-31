//! What there is to switch to: branches, the remotes', stashes and other work trees.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::paths::real as real_path;

use crate::git::Git;
use crate::paths::from_git;
use crate::repository::Repository;

/// Branches that are read, the ones last worked on. Nobody scrolls through more.
const MOST: usize = 400;
/// Lines of an answer about stashes that are read.
const MOST_STASHES: usize = 200;

/// A local branch, and how it stands to the one it follows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branch {
    /// Its name.
    pub name: String,
    /// The branch it follows, "origin/main"; empty when it follows none.
    pub upstream: String,
    /// Commits that the upstream lacks.
    pub ahead: u32,
    /// Commits that only the upstream has.
    pub behind: u32,
    /// HEAD is on it.
    pub is_current: bool,
}

/// Changes put aside.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stash {
    /// "stash@{0}", which is another one as soon as something is put aside or dropped.
    pub name: String,
    /// The commit it is, by which it stays known.
    pub hash: String,
    /// What it was put aside as.
    pub subject: String,
}

/// Another work tree of the same repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkTree {
    /// Where it is.
    pub path: PathBuf,
    /// Its branch, or the short name of the commit it is on.
    pub branch: String,
}

/// Everything the menu of branches lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branches {
    /// Local ones, the last worked on first.
    pub local: Vec<Branch>,
    /// The remotes' branches that no local one follows.
    pub remote: Vec<String>,
    /// The newest first.
    pub stashes: Vec<Stash>,
    /// The other work trees.
    pub work_trees: Vec<WorkTree>,
    /// The remotes by name. With none there is nothing to fetch, pull or push.
    pub remotes: Vec<String>,
}

/// Reads them all. Blocks: for a worker.
pub fn branches(repository: &Repository) -> io::Result<Branches> {
    let git = Git::open(repository)?;
    let refs = git.ask([
        "for-each-ref",
        "--sort=-committerdate",
        &format!("--count={MOST}"),
        "--format=%(refname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(HEAD)",
        "refs/heads",
        "refs/remotes",
    ])?;
    let (local, remote) = parse_refs(&String::from_utf8_lossy(&refs));
    let stashes = match git.commit("refs/stash")? {
        Some(_) => git.ask([
            "stash",
            "list",
            &format!("-n{MOST_STASHES}"),
            "--encoding=UTF-8",
            "--format=%gd%x1f%H%x1f%s",
        ])?,
        None => Vec::new(),
    };
    let trees = git.ask(["worktree", "list", "--porcelain", "-z"])?;
    Ok(Branches {
        local,
        remote,
        stashes: parse_stashes(&String::from_utf8_lossy(&stashes)),
        work_trees: parse_work_trees(&trees, repository.root()),
        remotes: git.settings.remotes(),
    })
}

/// The subject and the rest of the last commit's message, to start amending it from. Blocks:
/// for a worker.
pub(crate) fn last_message(repository: &Repository) -> io::Result<(String, String)> {
    let git = Git::open(repository)?;
    let args = ["log", "-1", "--encoding=UTF-8", "--format=%B", "HEAD", "--"];
    let message = git.ask(args)?;
    let message = String::from_utf8_lossy(&message);
    let message = message.trim_end();
    let (subject, body) = message.split_once('\n').unwrap_or((message, ""));
    Ok((subject.trim().into(), body.trim_start_matches('\n').into()))
}

fn parse_refs(told: &str) -> (Vec<Branch>, Vec<String>) {
    let (mut local, mut remote) = (Vec::new(), Vec::new());
    for line in told.lines() {
        let parts: Vec<&str> = line.split('\0').collect();
        let [name, upstream, track, head] = *parts.as_slice() else {
            continue;
        };
        if let Some(name) = name.strip_prefix("refs/heads/") {
            let count = |what: &str| {
                let part = track.split(", ").find_map(|part| part.strip_prefix(what));
                part.and_then(|n| n.trim().parse().ok()).unwrap_or(0)
            };
            local.push(Branch {
                name: name.into(),
                upstream: upstream.into(),
                ahead: count("ahead "),
                behind: count("behind "),
                is_current: head == "*",
            });
        } else if let Some(name) = name.strip_prefix("refs/remotes/")
            && name.contains('/')
            && !name.ends_with("/HEAD")
        {
            remote.push(name.to_owned());
        }
    }
    let followed: HashSet<&str> = local.iter().map(|branch| &*branch.upstream).collect();
    remote.retain(|name| !followed.contains(&**name));
    (local, remote)
}

fn parse_stashes(told: &str) -> Vec<Stash> {
    let stash = |line: &str| {
        let mut parts = line.splitn(3, '\x1f');
        Some(Stash {
            name: parts.next()?.to_owned(),
            hash: parts.next()?.to_owned(),
            subject: parts.next()?.to_owned(),
        })
    };
    told.lines().filter_map(stash).collect()
}

/// `git worktree list --porcelain -z` without the one at `root` and without those that have no
/// files.
fn parse_work_trees(told: &[u8], root: &Path) -> Vec<WorkTree> {
    let real = |path: &Path| real_path(path).unwrap_or_else(|_| path.to_owned());
    let root = real(root);
    // An empty piece ends each of them.
    let mut found = Vec::new();
    let mut tree = WorkTree::default();
    let mut is_bare = false;
    for piece in told.split(|&byte| byte == 0) {
        if let Some(at) = piece.strip_prefix(b"worktree ") {
            tree.path = from_git(at);
        } else if let Some(branch) = piece.strip_prefix(b"branch refs/heads/") {
            tree.branch = String::from_utf8_lossy(branch).into_owned();
        } else if let Some(hash) = piece.strip_prefix(b"HEAD ") {
            let hash = hash.get(..7).unwrap_or(hash);
            tree.branch = String::from_utf8_lossy(hash).into_owned();
        } else if piece == b"bare" {
            is_bare = true;
        } else if piece.is_empty() {
            let tree = std::mem::take(&mut tree);
            if !std::mem::take(&mut is_bare)
                && !tree.path.as_os_str().is_empty()
                && real(&tree.path) != root
            {
                found.push(tree);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Fixture;
    use maia_testkit::cases;

    #[test]
    fn the_menu_has_everything_there_is_to_switch_to() {
        let at = Fixture::new();
        at.commit("a.txt", "a\n", "Start\n\nAnd why.\nIndeed.");
        at.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        at.git(&["update-ref", "refs/remotes/origin/other", "HEAD"]);
        at.git(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ]);
        at.git(&["config", "remote.origin.url", "gone"]);
        at.git(&[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
        ]);
        at.git(&["branch", "-u", "origin/main"]);
        at.git(&["branch", "older"]);
        let other = at.outside("other");
        at.git(&[
            "worktree",
            "add",
            "-q",
            "-b",
            "beside",
            other.to_str().unwrap(),
        ]);
        at.write("a.txt", "b\n");
        at.git(&["stash", "push", "-q", "-m", "Half done"]);
        at.commit("a.txt", "c\n", "Next");
        let found = branches(&at.repository()).unwrap();
        assert_eq!(
            found.local.iter().find(|branch| branch.name == "main"),
            Some(&Branch {
                name: "main".into(),
                upstream: "origin/main".into(),
                ahead: 1,
                behind: 0,
                is_current: true
            })
        );
        assert_eq!(found.local.len(), 3);
        assert_eq!(found.remote, ["origin/other"]);
        assert_eq!(found.remotes, ["origin"]);
        assert_eq!(found.stashes.len(), 1);
        assert_eq!(found.stashes[0].name, "stash@{0}");
        assert_eq!(found.stashes[0].subject, "On main: Half done");
        let beside = WorkTree {
            path: other.clone(),
            branch: "beside".into(),
        };
        assert_eq!(found.work_trees, [beside]);
        let there = Repository::around(&other, &at.tools()).unwrap();
        let from_there = branches(&there).unwrap().work_trees;
        assert_eq!(from_there.len(), 1);
        assert_eq!(from_there[0].branch, "main");
        at.git(&["commit", "-q", "--amend", "-m", "Next\n\nAnd why.\nIndeed."]);
        let message = last_message(&at.repository()).unwrap();
        assert_eq!(message, ("Next".into(), "And why.\nIndeed.".into()));
    }

    #[test]
    fn a_repository_without_commits_has_none() {
        let at = Fixture::new();
        assert_eq!(branches(&at.repository()).unwrap(), Branches::default());
        assert!(last_message(&at.repository()).is_err());
    }

    #[test]
    fn answers_that_came_to_harm_bring_nothing_down() {
        let refs = "refs/heads/main\0origin/main\0[ahead 1, behind 2]\0*\nrefs/remotes/o/x\0\0\0\n";
        let trees = b"worktree /a\0HEAD 0123456789\0branch refs/heads/b\0\0worktree /c\0bare\0\0";
        cases(300, |dice| {
            let told = dice.damaged(refs.as_bytes());
            let (local, _) = parse_refs(&String::from_utf8_lossy(&told));
            assert!(local.len() <= told.len());
            let told = dice.damaged("stash@{0}\u{1f}abc\u{1f}Half done\n".as_bytes());
            parse_stashes(&String::from_utf8_lossy(&told));
            let trees = parse_work_trees(&dice.damaged(trees), Path::new("/a"));
            assert!(trees.iter().all(|tree| !tree.path.as_os_str().is_empty()));
        });
    }
}
