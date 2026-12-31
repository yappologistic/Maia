//! Unpacking onto a disk that takes "a" and "A" for one name, where one of the two would be written
//! over by the other: they are unpacked apart, and each after the first gets a number.

use std::collections::HashMap;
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
/// is the two alone: what is in the folder comes with it.
pub(super) fn groups(listing: &Listing, wanted: Option<&[PathBuf]>) -> Vec<Vec<PathBuf>> {
    let mut known: HashMap<Vec<String>, Vec<(&Path, bool)>> = HashMap::new();
    let wanted = wanted.map(Within::new);
    for item in listing.all() {
        if wanted.as_ref().is_none_or(|wanted| wanted.has(&item.path)) {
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
