//! What comes out of an archive, laid out in a folder of ours thing by thing.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use maia_base::folder::{About, Folder, Kind as What};
use maia_base::names::from_bytes;

use super::gather::names_in;
use super::listing::inside;
use super::pour::{Room, pour};
use super::tar::{Entry, Kind};
use super::unpack::found;
use crate::job::state::State;
use crate::place::Place;

/// Files that are being unpacked into a folder of ours.
pub(super) struct Laying<'a> {
    state: &'a State,
    archive: &'a Path,
    inside: Place,
    /// The folder of the last one, as the next is mostly in the same.
    last: Option<(PathBuf, Place)>,
    room: Room,
    /// Made last, so that nothing is unpacked through them.
    links: BTreeMap<PathBuf, Vec<u8>>,
    /// Of folders. What comes into one changes them.
    dates: Vec<(PathBuf, SystemTime)>,
}

impl<'a> Laying<'a> {
    /// What is in `archive` goes into the folder `into`.
    pub(super) fn new(state: &'a State, archive: &'a Path, into: &Path) -> io::Result<Self> {
        Ok(Self {
            state,
            archive,
            inside: Place::within(Folder::open(into, true)?, into),
            last: None,
            room: Room::beside(into),
            links: BTreeMap::new(),
            dates: Vec::new(),
        })
    }

    /// Lays out `entry`, whose bytes are those of `from`. A name that this system does not take is told, and the
    /// others go on.
    pub(super) fn lay(
        &mut self,
        path: &Path,
        entry: &Entry,
        from: &mut dyn Read,
    ) -> io::Result<()> {
        self.state.passing(path.file_name().unwrap_or_default());
        match self.put(path, entry, from) {
            Err(error) if error.kind() == io::ErrorKind::InvalidFilename => {
                self.state.problem(&self.archive.join(path), &error);
                Ok(())
            }
            // Whoever unpacks onto such a disk unpacks the two apart later.
            Err(error) if error.kind() == io::ErrorKind::IsADirectory && self.is_alike(path) => {
                Ok(())
            }
            done => done,
        }
    }

    /// Whether what is at `path` has another name, which its disk takes for the same.
    fn is_alike(&self, path: &Path) -> bool {
        let Ok(place) = found(&self.inside, path) else {
            return false;
        };
        let names = names_in(place.folder_path());
        names.is_ok_and(|names| names.iter().all(|name| name != place.name()))
    }

    fn put(&mut self, path: &Path, entry: &Entry, mut from: &mut dyn Read) -> io::Result<()> {
        match &entry.kind {
            Kind::Folder => {
                self.folder(path)?;
                let dated = entry.modified.map(|at| (path.to_path_buf(), at));
                self.dates.extend(dated);
            }
            Kind::File => {
                let to = self.free(path)?;
                let mut file = to.folder().new_file(to.name())?;
                pour(self.state, &mut from, &mut file, |more| {
                    self.room.take(more)
                })?;
                if let Some(at) = entry.modified {
                    let _ = file.set_modified(at);
                }
                if entry.is_fixed {
                    let mut rights = file.metadata()?.permissions();
                    rights.set_readonly(true);
                    let _ = file.set_permissions(rights);
                }
            }
            Kind::Same(other) => {
                let to = self.free(path)?;
                let (other, _) = inside(other).ok_or(io::ErrorKind::InvalidFilename)?;
                let other = found(&self.inside, &other)?;
                if other.look()?.kind != What::File {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                fs::hard_link(other.path(), to.path())?;
            }
            Kind::Link(target) => drop(self.links.insert(path.to_path_buf(), target.clone())),
            Kind::Other => {}
        }
        Ok(())
    }

    /// The place at `path`, with nothing there any more: the later one of a name counts.
    fn free(&mut self, path: &Path) -> io::Result<Place> {
        let above = path.parent().unwrap_or(Path::new(""));
        let place = match &self.last {
            Some((last, place)) if last == above => place.clone(),
            _ => {
                let place = self.folder(above)?;
                self.last = Some((above.to_path_buf(), place.clone()));
                place
            }
        };
        let place = place.beside(path.file_name().unwrap_or_default());
        self.links.remove(path);
        if let Ok(about) = place.look() {
            if about.is_folder() {
                return Err(io::ErrorKind::IsADirectory.into());
            }
            place.unlink()?;
        }
        Ok(place)
    }

    /// The places in the folder at `path`, which is made with those above it.
    fn folder(&mut self, path: &Path) -> io::Result<Place> {
        let mut place = self.inside.clone();
        let mut so_far = PathBuf::new();
        for name in path {
            so_far.push(name);
            // One that came before has given way to it.
            self.links.remove(&so_far);
            let at = place.beside(name);
            let is_there = match at.look() {
                Ok(about) if about.is_folder() => true,
                Ok(_) => {
                    at.unlink()?;
                    false
                }
                Err(_) => false,
            };
            if !is_there {
                at.folder().new_folder(at.name())?;
            }
            place = at.enter()?;
        }
        Ok(place)
    }

    /// Makes the links and gives the folders their dates.
    pub(super) fn finish(mut self) {
        for (path, target) in std::mem::take(&mut self.links) {
            // Written as this system has it.
            let target: PathBuf = Path::new(&from_bytes(target)).components().collect();
            let made = self
                .free(&path)
                .and_then(|to| to.folder().new_link(to.name(), &target));
            if let Err(error) = made {
                self.state.problem(&self.archive.join(&path), &error);
            }
        }
        // Not one that another disk or a mean archive has no date for.
        for (path, modified) in self.dates.drain(..).rev() {
            let _ = found(&self.inside, &path).and_then(|place| {
                let folder = place.folder().enter(place.name())?;
                let about = folder.about()?;
                folder.set_dates(&About { modified, ..about })
            });
        }
    }
}
