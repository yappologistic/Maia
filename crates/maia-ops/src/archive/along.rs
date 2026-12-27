//! What comes along from an archive into the new one that takes its place: all but what goes, and
//! some of it under other names.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use super::listing::inside;
use super::make::Packing;
use super::own::as_kept;

/// What becomes of one of them.
pub(super) enum Fate {
    Goes,
    Stays,
    Renamed(Vec<u8>),
}

pub(super) struct Along<'a> {
    gone: HashSet<&'a Path>,
    renamed: HashMap<&'a Path, &'a OsStr>,
    /// Those of both that were in it.
    met: HashSet<&'a Path>,
}

impl<'a> Along<'a> {
    /// The archive that comes along, and how.
    pub(super) fn of(packing: &Packing<'a>) -> Option<(&'a Path, Self)> {
        let (archive, gone) = packing.along?;
        let renamed = packing.renamed.iter();
        let renamed = renamed.map(|(path, name)| (path.as_path(), name.as_os_str()));
        let along = Self {
            gone: gone.iter().map(PathBuf::as_path).collect(),
            renamed: renamed.collect(),
            met: HashSet::new(),
        };
        Some((archive, along))
    }

    /// What becomes of the one that is `name` in the archive.
    pub(super) fn fate(&mut self, name: &[u8], is_folder: bool) -> Fate {
        let Some((path, dot)) = inside(name) else {
            // It leads out of the archive, and no change is about it.
            return Fate::Stays;
        };
        let gone = path.ancestors().filter_map(|above| self.gone.get(above));
        let gone: Vec<&Path> = gone.copied().collect();
        if !gone.is_empty() {
            self.met.extend(gone);
            return Fate::Goes;
        }
        let renamed = path.ancestors();
        let mut renamed = renamed.filter_map(|above| self.renamed.get_key_value(above));
        let Some((&from, &to)) = renamed.next() else {
            return Fate::Stays;
        };
        self.met.insert(from);
        let mut new = from.with_file_name(to);
        // Not joined when there is nothing to: that would add a slash.
        let rest = path.strip_prefix(from).unwrap_or(Path::new(""));
        if !rest.as_os_str().is_empty() {
            new.push(rest);
        }
        let (before, after) = (
            if dot { "./" } else { "" },
            if is_folder { "/" } else { "" },
        );
        Fate::Renamed([before.as_bytes(), &as_kept(&new), after.as_bytes()].concat())
    }

    /// Whether all that the change is about was there. If not, its names are others in the archive
    /// than where they were listed.
    pub(super) fn end(self) -> io::Result<()> {
        let mut all = self.gone.iter().chain(self.renamed.keys());
        match all.find(|path| !self.met.contains(**path)) {
            None => Ok(()),
            Some(path) => {
                let text = format!("{} isn't in it under that name", path.display());
                Err(io::Error::other(text))
            }
        }
    }
}
