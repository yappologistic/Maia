//! The pictures of a document that are files on this computer.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::{Path, PathBuf};

use super::address::local;

/// Pictures looked for in one document. Each one costs a look at the disk.
const MOST: usize = 2000;

/// A picture that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Its file.
    pub path: PathBuf,
    /// The address that a click on it leads to.
    pub link: Option<String>,
}

pub(super) struct Pictures<'a> {
    folder: Option<&'a Path>,
    /// By the address in the document. `None` for one that is not there.
    known: HashMap<String, Option<Picture>>,
}

impl<'a> Pictures<'a> {
    pub(super) fn new(folder: Option<&'a Path>) -> Self {
        Self {
            folder,
            known: HashMap::new(),
        }
    }

    /// Whether there is a file for this picture. If so, it is one of the document from now on.
    pub(super) fn add(&mut self, source: &str, link: Option<&str>) -> bool {
        let is_full = self.known.len() >= MOST;
        let picture = match self.known.entry(source.to_owned()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(_) if is_full => return false,
            Entry::Vacant(new) => {
                let path = self.folder.and_then(|folder| local(source, folder));
                let path = path.filter(|path| path.is_file());
                new.insert(path.map(|path| Picture { path, link: None }))
            }
        };
        let Some(picture) = picture else { return false };
        if picture.link.is_none() {
            picture.link = link.map(str::to_owned);
        }
        true
    }

    pub(super) fn found(self) -> HashMap<String, Picture> {
        self.known
            .into_iter()
            .filter_map(|(source, picture)| Some((source, picture?)))
            .collect()
    }
}
