//! Unpacking onto a disk that takes "a" and "A" for one name, where one of the two would be written
//! over by the other: they are unpacked apart, and each after the first gets a number.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use super::gather;
use super::listing::{Listing, Within};
use super::unpack::{Packed, found, unpack};
use crate::job::state::State;
use crate::landing;
use crate::place::{Place, folded};
use crate::remove;
use crate::stage::Stage;

/// Names that may be alike. Each takes the archive to be read once more, and one that is made to
/// annoy could have thousands.
const MOST: usize = 16;

/// Of all in the archive, or of `wanted` and all in those, what such a disk takes for one and the
/// same. Folders that are alike only become one, which loses nothing. Of a folder and a file it
/// is the two alone: what is in the folder comes with it. A folder that something wanted is in
/// counts as well, as it is made for that.
pub(super) fn groups(listing: &Listing, wanted: Option<&[PathBuf]>) -> Vec<Vec<PathBuf>> {
    let mut known: HashMap<Vec<String>, Vec<(&Path, bool)>> = HashMap::new();
    let above: HashSet<&Path> = wanted
        .into_iter()
        .flatten()
        .flat_map(|it| above(it))
        .collect();
    let wanted = wanted.map(Within::new);
    let is_wanted = |path: &Path| match &wanted {
        Some(wanted) => wanted.has(path) || above.contains(path),
        None => true,
    };
    for item in listing.all() {
        if is_wanted(&item.path) {
            let key = item.path.iter().map(folded).collect();
            known
                .entry(key)
                .or_default()
                .push((&item.path, item.folder));
        }
    }
    let lost = |all: &&Vec<(&Path, bool)>| all.len() > 1 && all.iter().any(|(_, folder)| !folder);
    let mut groups: Vec<&Vec<(&Path, bool)>> = known.values().filter(lost).collect();
    // Those further out first.
    groups.sort_by_cached_key(|all| all.first().map(|(path, _)| (path.iter().count(), *path)));
    let mut outer = Within::default();
    groups.retain(|all| {
        let is_outer = !all.iter().any(|(path, _)| outer.has(path));
        if is_outer {
            all.iter().for_each(|(path, _)| outer.add(path));
        }
        is_outer
    });
    let paths = |all: &Vec<(&Path, bool)>| all.iter().map(|(path, _)| path.to_path_buf()).collect();
    groups.into_iter().map(paths).collect()
}

/// The folders that `path` is in.
fn above(path: &Path) -> impl Iterator<Item = &Path> {
    path.ancestors().skip(1)
}

/// `wanted`, with those folders whole that are alike with something else of it: a program puts a
/// folder in the place of a file only when it is asked for the folder itself. What else is in it
/// goes away with the place it is unpacked to.
pub(super) fn with_folders(listing: &Listing, wanted: &[PathBuf]) -> Vec<PathBuf> {
    let mut all = wanted.to_vec();
    let known: HashSet<&PathBuf> = wanted.iter().collect();
    let groups = groups(listing, Some(wanted)).into_iter().flatten();
    all.extend(groups.filter(|path| !known.contains(path)));
    all
}

/// Whether the person is told that `path` has another name, of `wanted` or of everything when that
/// is empty. What is wanted by itself comes to lie beside the rest of it, wherever it was, and
/// keeps its name when nothing of that is alike.
pub(super) fn is_told(path: &Path, wanted: &[PathBuf]) -> bool {
    let name = |path: &Path| path.file_name().map(folded);
    let is_wanted = |path: &Path| wanted.iter().any(|it| it == path);
    if is_wanted(path) {
        return wanted.iter().any(|it| it != path && name(it) == name(path));
    }
    wanted.is_empty() || above(path).any(is_wanted)
}

/// Where what was at `path` is in the end: it or folders it is in can have another name.
pub(super) fn place_of(path: &Path, renamed: &HashMap<PathBuf, PathBuf>) -> PathBuf {
    let mut parts: Vec<&OsStr> = path
        .ancestors()
        .filter_map(|part| renamed.get(part).map_or(part, PathBuf::as_path).file_name())
        .collect();
    parts.reverse();
    parts.into_iter().collect()
}

/// Does after unpacking into `into` what the disk could not, with `stage` for what is on its way.
/// Says what has another name now, and which.
pub(super) fn set_right(
    packed: &Packed<'_>,
    state: &State,
    (listing, wanted): (&Listing, Option<&[PathBuf]>),
    into: &Path,
    stage: &Stage,
) -> io::Result<HashMap<PathBuf, PathBuf>> {
    let mut renamed = HashMap::new();
    let groups = groups(listing, wanted);
    let Some(rounds) = groups.iter().map(Vec::len).max() else {
        return Ok(renamed);
    };
    if let Some(all) = groups.iter().find(|all| all.len() > MOST) {
        return Err(gather::alike(all.first().map_or(into, PathBuf::as_path)));
    }
    let folder = Place::new(&into.join("x"))?;
    for round in 0..rounds {
        let these: Vec<PathBuf> = groups
            .iter()
            .filter_map(|all| all.get(round))
            .cloned()
            .collect();
        let apart = Stage::new(stage.inside(), "alike".as_ref())?;
        let at = apart.path();
        unpack(packed, state, Some((&these, listing)), &at)?;
        // Of a folder again: there may be more of the kind in it.
        let below = set_right(packed, state, (listing, Some(&these)), &at, stage)?;
        renamed.extend(below);
        for path in these {
            let to = found(&folder, &path)?;
            if round == 0 {
                // One of them, and nobody can say which.
                remove::ours(&to)?;
            }
            let new = found(apart.inside(), &path)?;
            let new = landing::beside(&new, &to, to.name())?;
            if new.name() != to.name() {
                let new = path.with_file_name(new.name());
                renamed.insert(path, new);
            }
        }
    }
    Ok(renamed)
}
