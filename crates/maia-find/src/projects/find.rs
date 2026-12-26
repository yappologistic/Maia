use std::cmp::Reverse;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::SystemTime;

use maia_base::files;
use maia_base::work::Cancel;
use maia_fs::walk::{Folder, Options, walk};

use crate::builds::skip_in;

/// How far below the home folder a repository is looked for: `~/src/host/person/name` is 4.
const DEPTH: u16 = 5;
/// Folders looked into: a home full of data must not keep the disk busy for long.
const VISITS: usize = 200_000;
/// The file of roots, read back: some ten thousand of them.
const LONGEST: u64 = 2 << 20;
/// The files of a repository that hold one line.
const LINE: u64 = 4096;

/// A repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// Its top folder.
    pub root: PathBuf,
    /// The name of that folder.
    pub name: String,
    /// The branch checked out, or the first letters of the commit when none is.
    pub branch: String,
    /// When git last wrote to it: a commit, a checkout, something staged.
    pub active: Option<SystemTime>,
}

/// The repositories below `home`, in the order of their paths: folders that hold a `.git`, which
/// is a file in a work tree or a submodule. Hidden folders, build output, links and other file
/// systems are not looked in, nor is a repository.
pub fn find(home: &Path, cancel: &Cancel) -> Vec<PathBuf> {
    let options = Options {
        hidden: false,
        other_disks: false,
        threads: 0,
    };
    let visits = AtomicUsize::new(0);
    let visit = |folder: &mut Folder<'_>, (): &(), found: &mut Vec<PathBuf>| {
        let is_one = folder.names.has(b".git");
        if is_one {
            found.push(folder.path.to_path_buf());
        }
        // Settings kept in git make the home folder one; what is below it still counts.
        let inside = is_one && folder.depth > 0;
        if inside || folder.depth >= DEPTH || visits.fetch_add(1, Relaxed) >= VISITS {
            folder.skip_all();
        } else {
            skip_in(folder);
        }
    };
    let mut found = walk(home, &options, cancel, (), visit)
        .unwrap_or_default()
        .concat();
    found.sort_unstable();
    found
}

/// The first line of a small file.
pub(super) fn line(path: &Path) -> Option<Vec<u8>> {
    let mut text = files::read_start(path, LINE)?;
    let end = memchr::memchr(b'\n', &text).unwrap_or(text.len());
    text.truncate(end);
    Some(text.trim_ascii().to_vec())
}

/// Where the data of the repository at `root` is: its `.git`, or the folder a `.git` file names.
pub(super) fn data(root: &Path) -> Option<PathBuf> {
    let git = root.join(".git");
    let kind = std::fs::metadata(&git).ok()?.file_type();
    if kind.is_dir() {
        return Some(git);
    }
    let line = line(&git)?;
    let named = line.strip_prefix(b"gitdir:")?.trim_ascii();
    // From the root on, when it is not a path of its own.
    Some(root.join(OsStr::from_bytes(named)))
}

/// The branch that a `HEAD` names, or the first seven letters of its commit.
fn branch(head: &[u8]) -> String {
    match head.strip_prefix(b"ref:") {
        Some(name) => {
            let name = name.trim_ascii();
            let name = name.strip_prefix(b"refs/heads/").unwrap_or(name);
            String::from_utf8_lossy(name).into_owned()
        }
        None => String::from_utf8_lossy(head).chars().take(7).collect(),
    }
}

/// The project at `root` as its files say now; `None` when it is no repository.
pub fn read(root: &Path) -> Option<Project> {
    let data = data(root)?;
    let head = line(&data.join("HEAD"))?;
    let written = |name| std::fs::metadata(data.join(name)).ok()?.modified().ok();
    let name = root.file_name().unwrap_or(root.as_os_str());
    Some(Project {
        root: root.to_path_buf(),
        name: name.to_string_lossy().into_owned(),
        branch: branch(&head),
        active: ["HEAD", "index"].into_iter().filter_map(written).max(),
    })
}

/// Puts projects in order: the ones visited last first, then the rest by when git last wrote to
/// them. `recent` are the folders visited, the last one first; one inside a project counts for the
/// innermost it is in.
pub fn rank(mut projects: Vec<Project>, recent: &[PathBuf]) -> Vec<Project> {
    let mut visited: HashMap<&Path, usize> = projects
        .iter()
        .map(|project| (&*project.root, usize::MAX))
        .collect();
    for (at, folder) in recent.iter().enumerate() {
        let known = |folder: &&Path| visited.contains_key(folder);
        if let Some(root) = folder.ancestors().find(known)
            && let Some(first) = visited.get_mut(root)
        {
            *first = at.min(*first);
        }
    }
    let visited: Vec<usize> = projects
        .iter()
        .map(|project| visited.get(&*project.root).copied().unwrap_or(usize::MAX))
        .collect();
    let mut keyed: Vec<_> = visited.into_iter().zip(projects.drain(..)).collect();
    keyed.sort_by_cached_key(|(visited, project)| {
        let name = project.name.to_lowercase();
        (*visited, Reverse(project.active), name)
    });
    keyed.into_iter().map(|(_, project)| project).collect()
}

/// The roots found the last time.
pub(super) fn kept(file: &Path) -> Vec<PathBuf> {
    let text = files::read_start(file, LONGEST).unwrap_or_default();
    text.split(|&byte| byte == b'\n')
        .filter(|line| line.starts_with(b"/"))
        .map(|line| std::ffi::OsString::from_vec(line.to_vec()).into())
        .collect()
}

/// Keeps the roots for the next time, one on each line.
pub(super) fn keep(file: &Path, projects: &[Project]) -> io::Result<()> {
    let mut text = Vec::new();
    for project in projects {
        let root = project.root.as_os_str().as_bytes();
        if !root.contains(&b'\n') {
            text.extend_from_slice(root);
            text.push(b'\n');
        }
    }
    files::write_whole(file, &text)
}
