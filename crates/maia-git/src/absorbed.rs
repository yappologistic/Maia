//! The git folders of submodules, which a repository keeps in its own: `.git/modules/<name>`.
//!
//! git goes by the settings there even when the submodule's files are not checked out, and when
//! the index has no such submodule yet: a fetch, or a switch to a commit that has it, is enough.

use std::io;
use std::path::{Path, PathBuf};

use crate::repository::{Repository, odd};

/// Folders looked at. Each submodule has some 270 of them, most with the objects in them.
const MOST_FOLDERS: usize = 200_000;
/// A name with more slashes than this is no name anyone gave. Links that lead in a circle end
/// here too.
const DEEPEST: usize = 24;

/// Every git folder below the `modules` of this work tree and of the repository it belongs to,
/// as (its name, itself). Links are followed, as git does. An error when there is more than can
/// be looked at.
pub(crate) fn absorbed(repository: &Repository) -> io::Result<Vec<(PathBuf, PathBuf)>> {
    let mut roots: Vec<PathBuf> = [repository.git_folder(), repository.common_folder()]
        .into_iter()
        .flatten()
        .map(|folder| folder.join("modules"))
        .collect();
    roots.dedup();
    let mut found = Vec::new();
    let mut looked_at = 0;
    for root in roots {
        let mut waiting = vec![(root.clone(), 0)];
        while let Some((folder, depth)) = waiting.pop() {
            looked_at += 1;
            if looked_at > MOST_FOLDERS || depth > DEEPEST {
                return Err(odd("It has too many submodules to check"));
            }
            let entries = match std::fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            // One may be inside another: "a" and "a/b" are both names git takes.
            for entry in entries {
                let entry = entry?;
                let kind = entry.file_type()?;
                if kind.is_dir() || kind.is_symlink() && entry.path().is_dir() {
                    waiting.push((entry.path(), depth + 1));
                }
            }
            if is_git_folder(&folder) {
                let name = folder.strip_prefix(&root).unwrap_or(&folder);
                found.push((name.to_path_buf(), folder.clone()));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Whether git would take `folder` for one: it has a HEAD, and its objects here or elsewhere.
fn is_git_folder(folder: &Path) -> bool {
    let has = |name: &str| std::fs::symlink_metadata(folder.join(name)).is_ok();
    has("HEAD") && (has("objects") && has("refs") || has("commondir"))
}
