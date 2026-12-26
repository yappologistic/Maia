//! The hooks a repository brings along. git runs them without asking, and one that came in an
//! archive or a download can do anything. So they are programs of the repository's own like its
//! filters: a change that would run one is refused until the person agreed to it.
//!
//! The person's own hooks, in a folder that their own settings name, run as they do at a terminal.

use std::ffi::OsString;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::guard::{OwnProgram, Runs, Settings, plain_git, submodules};
use crate::repository::{Repository, odd};
use crate::versions::Versions;

/// What git may run whenever it writes the index or moves a branch.
const ALWAYS: [&str; 2] = ["post-index-change", "reference-transaction"];

/// For switching to a branch or a commit.
pub(crate) const SWITCHING: &[&str] = &["post-checkout"];
/// For making commits.
pub(crate) const COMMITTING: &[&str] = &[
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "post-rewrite",
    "pre-auto-gc",
];
/// For a merge.
pub(crate) const MERGING: &[&str] = &[
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "post-merge",
    "pre-auto-gc",
];
/// For getting what is new.
pub(crate) const FETCHING: &[&str] = &["pre-auto-gc"];
/// For sending.
pub(crate) const PUSHING: &[&str] = &["pre-push"];
/// For what may be a merge or a rebase, all the way through.
pub(crate) const JOINING: &[&str] = &[
    "pre-rebase",
    "post-checkout",
    "pre-merge-commit",
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "post-merge",
    "post-rewrite",
    "pre-auto-gc",
];

/// The hooks among `names` that are the repository's own and would run. None are looked for when
/// there are no names: the change runs without any.
pub(crate) fn own(
    repository: &Repository,
    settings: &Settings,
    names: &[&str],
) -> io::Result<Vec<OwnProgram>> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = within(repository, settings, names, None)?;
    // git fetches in submodules as well, and moves their branches.
    for (path, inner) in submodules(repository)? {
        let settings = Settings::read(&inner)?;
        found.extend(within(&inner, &settings, &[], Some(&path))?);
    }
    Ok(found)
}

fn within(
    repository: &Repository,
    settings: &Settings,
    names: &[&str],
    submodule: Option<&Path>,
) -> io::Result<Vec<OwnProgram>> {
    let folder = folder(repository)?;
    if !is_own(repository, settings, &folder) {
        return Ok(Vec::new());
    }
    let would_run = names.iter().chain(&ALWAYS).filter_map(|name| {
        let hook = folder.join(name);
        // Those git puts there as examples have another name, and one that may not be run isn't.
        let about = std::fs::metadata(&hook).ok()?;
        let runs = about.is_file() && about.permissions().mode() & 0o111 != 0;
        let shown = hook.strip_prefix(repository.root()).unwrap_or(&hook);
        runs.then(|| OwnProgram {
            runs: Runs::OnHook,
            setting: (*name).to_owned(),
            command: shown.display().to_string(),
            submodule: submodule.map(Path::to_path_buf),
            versions: Versions::of_file(&hook),
        })
    });
    Ok(would_run.collect())
}

/// Where git looks for hooks in this repository: the settings may name another folder, and a
/// linked work tree has those of the main one.
fn folder(repository: &Repository) -> io::Result<PathBuf> {
    let said = plain_git(repository)?
        .args(["rev-parse", "--git-path", "hooks"])
        .run()?
        .or_complaint()?;
    let path = said.strip_suffix(b"\n").unwrap_or(&said);
    if path.is_empty() {
        return Err(odd("git doesn't say where its hooks are"));
    }
    Ok(repository.root().join(OsString::from_vec(path.to_vec())))
}

/// Whether what is in `folder` came with the repository. The person's own settings may name a
/// folder too: it is theirs, unless it is one that every repository has within it.
fn is_own(repository: &Repository, settings: &Settings, folder: &Path) -> bool {
    if settings.is_own("core.hookspath") != Some(false) {
        return true;
    }
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let Some(folder) = real(folder) else {
        return false;
    };
    let places = [Some(repository.root().to_owned()), repository.git_folder()];
    places
        .into_iter()
        .flatten()
        .filter_map(|place| real(&place))
        .any(|place| folder.starts_with(place))
}
