//! Which work tree a folder is in, and what is asked of it.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;

use crate::paths::from_git;
use maia_base::files::read_start;
use maia_base::paths::real;
use maia_base::tool::Tools;
use maia_base::work::Cancel;

/// The files that say where a git folder is hold one path.
const LONGEST_POINTER: u64 = 8 << 10;

/// A work tree of git, found on the disk. Cloning it is cheap, and every question to git starts
/// from one.
#[derive(Clone, Debug)]
pub struct Repository {
    root: Arc<Path>,
    /// The real folder above the root. git looks no further up than this, so what it answers is
    /// always about the tree that was found here.
    above: Option<Arc<Path>>,
    pub(crate) tools: Tools,
    pub(crate) cancel: Cancel,
}

impl Repository {
    /// The work tree around `folder`, as this path reaches it: through a link, the root is below
    /// that link. `None` outside of one and inside `.git` itself. Looks at the disk a few times
    /// and runs nothing.
    pub fn around(folder: &Path, tools: &Tools) -> Option<Self> {
        let real_folder = real(folder).ok()?;
        let root = folder.ancestors().find(|above| is_work_tree(above))?;
        let real_root = real(root).ok()?;
        // A link below the root may lead out of the tree, and git knows nothing of what is there.
        let within = real_folder.strip_prefix(&real_root).ok()?;
        if within.components().any(|part| part.as_os_str() == ".git") {
            return None;
        }
        Some(Self {
            root: root.into(),
            above: real_root.parent().map(Into::into),
            tools: tools.clone(),
            cancel: Cancel::new(),
        })
    }

    /// The same work tree; what is asked through it ends when `cancel` is given.
    #[must_use]
    pub fn until(mut self, cancel: &Cancel) -> Self {
        self.cancel = cancel.clone();
        self
    }

    /// What git prints for a question that changes nothing. Whatever the repository's own
    /// settings name is not run, so git is kept from asking for the state of the files in
    /// submodules, whose settings are not guarded here. Blocks until git is done.
    ///
    /// # Errors
    ///
    /// Git's complaint, or that there is no git.
    pub fn ask(&self, question: &[&str]) -> io::Result<Vec<u8>> {
        let (command, rest) = question.split_first().unwrap_or((&"help", &[]));
        let looks_below = matches!(*command, "status" | "diff" | "diff-files" | "diff-index");
        let stay_out = looks_below.then_some("--ignore-submodules=dirty");
        let all = [*command].into_iter().chain(stay_out);
        crate::git::Git::open(self)?.ask(all.chain(rest.iter().copied()))
    }

    /// The top of the work tree.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn above(&self) -> Option<&Path> {
        self.above.as_deref()
    }

    /// `path` from the top of the work tree; `None` when it is not in it.
    pub fn relative<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.strip_prefix(&self.root).ok()
    }

    /// Where `relative` is on the disk, when it cannot lead out of the work tree: no `..`, and
    /// none of the folders on the way is a link. What git prints is checked like everything
    /// else, and the tree may have changed since it was printed.
    pub(crate) fn inside(&self, relative: &Path) -> Option<PathBuf> {
        let mut at = self.root.to_path_buf();
        let mut parts = relative.components().peekable();
        parts.peek()?;
        while let Some(part) = parts.next() {
            let Component::Normal(name) = part else {
                return None;
            };
            at.push(name);
            if parts.peek().is_some() && fs::symlink_metadata(&at).is_ok_and(|a| a.is_symlink()) {
                return None;
            }
        }
        Some(at)
    }

    /// The git folder of this work tree: where a merge in progress leaves its notes.
    pub(crate) fn git_folder(&self) -> Option<PathBuf> {
        let own = self.root.join(".git");
        if own.is_dir() {
            return Some(own);
        }
        let told = pointer(&read_start(&own, LONGEST_POINTER)?)?;
        Some(self.root.join(told))
    }

    /// The git folder that all work trees of one repository share: where its commits are.
    pub(crate) fn common_folder(&self) -> Option<PathBuf> {
        let own = self.git_folder()?;
        let shared = read_start(&own.join("commondir"), LONGEST_POINTER);
        let shared = shared.and_then(|told| path_line(&told));
        Some(shared.map_or_else(|| own.clone(), |shared| own.join(shared)))
    }
}

/// Whether `folder` has a `.git` that git would take: a folder with what a repository needs, or
/// the file a linked work tree or a submodule has. An empty `.git` is passed over, as git does.
fn is_work_tree(folder: &Path) -> bool {
    let own = folder.join(".git");
    let Ok(about) = fs::metadata(&own) else {
        return false;
    };
    if about.is_dir() {
        let has = |name: &str| fs::symlink_metadata(own.join(name)).is_ok();
        let shared = read_start(&own.join("commondir"), LONGEST_POINTER);
        let shared = shared.and_then(|told| path_line(&told));
        has("HEAD") && shared.map_or_else(|| has("objects") && has("refs"), |to| stays(folder, &to))
    } else {
        let told = read_start(&own, LONGEST_POINTER).and_then(|told| pointer(&told));
        told.is_some_and(|to| stays(folder, &to))
    }
}

/// Whether `to`, which a file in `folder` names, is not on some other computer. Windows signs in
/// to every computer whose files are opened, so a folder from somewhere could have it show its
/// password there. Only what is on that computer already may lead to it.
fn stays(folder: &Path, to: &Path) -> bool {
    let share = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => None,
            _ => Some(prefix.as_os_str().to_ascii_lowercase()),
        },
        _ => None,
    };
    share(to).is_none_or(|there| share(folder) == Some(there))
}

/// The folder a `.git` file names.
fn pointer(told: &[u8]) -> Option<PathBuf> {
    path_line(told.strip_prefix(b"gitdir:")?)
}

fn path_line(told: &[u8]) -> Option<PathBuf> {
    let line = told.split(|&byte| byte == b'\n').next()?.trim_ascii();
    (!line.is_empty()).then(|| from_git(line))
}

/// An error for something that only a person's change of the disk explains.
pub(crate) fn odd(why: &str) -> io::Error {
    io::Error::other(why.to_owned())
}

#[cfg(test)]
mod tests {
    use maia_testkit::link;

    use super::*;
    use crate::testing::Fixture;

    fn root_of(folder: &Path) -> Option<PathBuf> {
        Repository::around(folder, &Tools::system()).map(|found| found.root().to_path_buf())
    }

    #[test]
    fn the_root_is_where_this_path_reaches_it() {
        let at = Fixture::new();
        at.write("src/deep/a.txt", "a\n");
        at.write("empty/.git/note", "not a repository\n");
        let root = at.root();
        assert_eq!(root_of(&root.join("src/deep")).as_deref(), Some(root));
        assert_eq!(root_of(root).as_deref(), Some(root));
        assert_eq!(root_of(&root.join("empty")).as_deref(), Some(root));
        assert_eq!(root_of(&root.join("gone")), None);
        assert_eq!(root_of(&root.join(".git/refs")), None, "inside .git itself");
    }

    #[test]
    #[cfg(windows)]
    fn a_folder_does_not_lead_to_another_computer() {
        let folder = maia_testkit::TempFolder::new();
        for (to, may) in [
            ("//server/share/x", false),
            (r"\\server\share\x", false),
            (r"\\?\UNC\server\share\x", false),
            ("C:/x", true),
            ("../x", true),
        ] {
            fs::write(folder.path().join(".git"), format!("gitdir: {to}\n")).unwrap();
            assert_eq!(is_work_tree(folder.path()), may, "{to}");
        }
        let there = |path| stays(Path::new(r"\\SERVER\share\sub"), Path::new(path));
        assert!(there(r"\\server\share\x"));
        assert!(!there(r"\\other\share\x"));
    }

    #[test]
    fn a_link_leads_into_a_tree_and_not_out_of_it() {
        let at = Fixture::new();
        at.write("src/a.txt", "a\n");
        let there = at.outside("link");
        if !link(at.root(), &there) {
            return;
        }
        assert_eq!(root_of(&there.join("src")), Some(there));
        let out = at.root().join("out");
        assert!(link(at.outside(""), &out));
        assert_eq!(root_of(&out), None);
        let repository = at.repository();
        let inside = |path: &str| repository.inside(Path::new(path));
        assert_eq!(inside("out"), Some(out), "the link itself");
        assert_eq!(inside("out/settings"), None);
    }

    #[test]
    fn a_question_is_answered_by_git_itself() {
        let at = Fixture::new();
        at.write("src/main.rs", "fn main() {}\n");
        at.write("notes.txt", "a\n");
        at.git(&["add", "src/main.rs"]);
        let said = at.repository().ask(&["ls-files", "-z"]).unwrap();
        assert_eq!(said, b"src/main.rs\0");
        assert!(at.repository().ask(&["no-such-question"]).is_err());
    }

    #[test]
    fn a_linked_work_tree_has_its_own_notes_and_shared_commits() {
        let at = Fixture::new();
        at.commit("a.txt", "a\n", "Start");
        let other = at.outside("other");
        at.git(&["worktree", "add", "-q", other.to_str().unwrap()]);
        let linked = Repository::around(&other, &Tools::system()).unwrap();
        let own = linked.git_folder().unwrap();
        assert!(own.join("HEAD").is_file() && own.ends_with(".git/worktrees/other"));
        assert_eq!(
            real(&linked.common_folder().unwrap()).unwrap(),
            real(&at.root().join(".git")).unwrap()
        );
    }

    #[test]
    fn paths_do_not_lead_out_of_the_tree() {
        let at = Fixture::new();
        at.write("src/a.txt", "a\n");
        let repository = at.repository();
        let inside = |path: &str| repository.inside(Path::new(path));
        assert_eq!(inside("src/a.txt"), Some(at.root().join("src/a.txt")));
        for out in ["../x", "/etc/passwd", "src/../../x", ""] {
            assert_eq!(inside(out), None, "{out}");
        }
    }
}
