//! What was read of a folder, or of everything below one, in as little memory as it takes.
//!
//! Items come in [`Batch`]es that never change once made: their names lie one after the other in
//! one block, and the rest of each is a fixed 48 bytes. A [`Listing`] is a list of such batches,
//! so a copy for a worker costs next to nothing, and an item is a number.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::names;

use crate::kind::Kind;
use crate::marks::Marks;

/// A time that is not known.
const NO_TIME: i64 = i64::MIN;

mod flag {
    pub(super) const FOLDER: u8 = 1;
    pub(super) const LINK: u8 = 2;
    pub(super) const HIDDEN: u8 = 4;
    pub(super) const INSIDE_HIDDEN: u8 = 8;
    pub(super) const SYSTEM: u8 = 16;
}

/// What a mode says of the type, in its highest bits.
mod kind {
    pub(super) const MASK: u32 = 0o170_000;
    pub(super) const PIPE: u32 = 0o010_000;
    pub(super) const CHARACTERS: u32 = 0o020_000;
    pub(super) const FOLDER: u32 = 0o040_000;
    pub(super) const BLOCKS: u32 = 0o060_000;
    pub(super) const FILE: u32 = 0o100_000;
    pub(super) const LINK: u32 = 0o120_000;
    pub(super) const SOCKET: u32 = 0o140_000;
}

/// What a file says about itself.
#[derive(Clone, Copy, Debug)]
pub struct About {
    /// Its type and permissions as Unix writes them, a link's being those of its target. Where
    /// files have no permissions they say whether the system runs it.
    pub mode: u32,
    /// Whether it is a link.
    pub link: bool,
    /// Whether it is marked as one not to show. One that is only called so need not be.
    pub hidden: bool,
    /// Whether it is marked as the system's own.
    pub system: bool,
    /// Its owner's number.
    pub owner: u32,
    /// Its length in bytes.
    pub size: u64,
    /// When it changed, in nanoseconds since 1970.
    pub modified: Option<i64>,
    /// When it was made, where the file system knows.
    pub created: Option<i64>,
    /// When it was last read.
    pub accessed: Option<i64>,
}

impl Default for About {
    fn default() -> Self {
        Self {
            mode: 0,
            link: false,
            hidden: false,
            system: false,
            owner: u32::MAX,
            size: 0,
            modified: None,
            created: None,
            accessed: None,
        }
    }
}

impl About {
    /// Of something that is no file on this disk, such as an entry of an archive.
    pub fn made_up(folder: bool, size: u64, modified: Option<i64>) -> Self {
        let mode = if folder { 0o040_755 } else { 0o100_644 };
        Self {
            mode,
            size,
            modified,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Record {
    name_at: u32,
    owner: u32,
    name_len: u16,
    /// Where the extension starts in the name.
    extension: u16,
    /// `st_mode` has 16 bits.
    mode: u16,
    flags: u8,
    kind: Kind,
    size: u64,
    modified: i64,
    created: i64,
    accessed: i64,
}

/// A name longer than the kernel allows can come from an archive; the rest is not shown.
const LONGEST: usize = u16::MAX as usize;

impl Record {
    fn new(name: &[u8], name_at: u32, about: &About, inside_hidden: bool) -> Self {
        let folder = about.mode & kind::MASK == kind::FOLDER;
        let program = is_program(about.mode, folder);
        let mut flags = 0;
        for (on, flag) in [
            (folder, flag::FOLDER),
            (about.link, flag::LINK),
            (about.hidden || names::is_hidden(name), flag::HIDDEN),
            (inside_hidden, flag::INSIDE_HIDDEN),
            (about.system, flag::SYSTEM),
        ] {
            flags |= if on { flag } else { 0 };
        }
        let extension = if folder {
            name.len()
        } else {
            names::extension_at(name)
        };
        Self {
            name_at,
            owner: about.owner,
            name_len: name.len() as u16,
            extension: extension as u16,
            mode: about.mode as u16,
            flags,
            kind: Kind::of(name, folder, program),
            size: if folder { 0 } else { about.size },
            modified: about.modified.unwrap_or(NO_TIME),
            created: about.created.unwrap_or(NO_TIME),
            accessed: about.accessed.unwrap_or(NO_TIME),
        }
    }
}

/// A folder some items of a batch are in.
#[derive(Clone, Copy, Debug)]
struct Parent {
    /// Its path below the root, in the batch's names.
    path_at: u32,
    path_len: u32,
    /// Its first item; they lie together.
    first: u32,
    depth: u16,
    hidden: bool,
}

/// Items read together. Made once by a [`Builder`], then only read.
#[derive(Debug, Default)]
pub struct Batch {
    names: Box<[u8]>,
    records: Box<[Record]>,
    parents: Box<[Parent]>,
    /// Where each item is, when that is not its name in its folder.
    places: Option<Box<[PathBuf]>>,
}

/// Puts a [`Batch`] together: a folder, then the items in it, then the next folder.
#[derive(Debug, Default)]
pub struct Builder {
    names: Vec<u8>,
    records: Vec<Record>,
    parents: Vec<Parent>,
    places: Vec<PathBuf>,
}

impl Builder {
    /// A batch of the root's own items.
    pub fn top() -> Self {
        let mut builder = Self::default();
        builder.folder(Path::new(""), false);
        builder
    }

    /// The items that follow are in this folder, `below` the root. `is_hidden` when it, or one
    /// above it, is marked as one not to show; what they are called is seen to here.
    pub fn folder(&mut self, below: &Path, is_hidden: bool) {
        let bytes = below.as_os_str().as_encoded_bytes();
        self.parents.push(Parent {
            path_at: self.names.len() as u32,
            path_len: bytes.len() as u32,
            first: self.records.len() as u32,
            depth: depth(below),
            hidden: is_hidden
                || below
                    .components()
                    .any(|part| names::is_hidden(part.as_os_str().as_encoded_bytes())),
        });
        self.names.extend_from_slice(bytes);
    }

    /// Adds an item to the last folder.
    pub fn item(&mut self, name: &[u8], about: &About) {
        // Numbers are 32 bits wide. No listing gets near that; one that did stays short.
        if self.names.len() > u32::MAX as usize - (name.len() + 1) {
            return;
        }
        let name = name.get(..LONGEST).unwrap_or(name);
        let inside_hidden = self.parents.last().is_some_and(|parent| parent.hidden);
        self.records.push(Record::new(
            name,
            self.names.len() as u32,
            about,
            inside_hidden,
        ));
        self.names.extend_from_slice(name);
    }

    /// Adds an item shown as `label` that is at `place`, wherever that is: a drive. A batch has
    /// either such items or ordinary ones.
    pub fn placed(&mut self, label: &str, place: PathBuf, about: &About) {
        self.item(label.as_bytes(), about);
        self.places.push(place);
    }

    /// How many items it has so far.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether it has none.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The batch; the builder starts again.
    pub fn finish(&mut self) -> Batch {
        let places = std::mem::take(&mut self.places);
        Batch {
            names: std::mem::take(&mut self.names).into(),
            records: std::mem::take(&mut self.records).into(),
            parents: std::mem::take(&mut self.parents).into(),
            places: (!places.is_empty()).then(|| places.into()),
        }
    }
}

fn depth(below: &Path) -> u16 {
    below.components().count().min(usize::from(u16::MAX)) as u16
}

fn is_program(mode: u32, folder: bool) -> bool {
    !folder && mode & kind::MASK == kind::FILE && mode & 0o111 != 0
}

impl Batch {
    /// How many items it has.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether it has none.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    fn bytes(&self, at: u32, length: usize) -> &[u8] {
        let at = at as usize;
        self.names.get(at..at + length).unwrap_or_default()
    }

    fn parent_path(&self, parent: &Parent) -> &Path {
        // It was a path when it came in.
        let path = names::borrowed(self.bytes(parent.path_at, parent.path_len as usize));
        path.map_or(Path::new(""), Path::new)
    }

    fn parent_of(&self, local: u32) -> Option<&Parent> {
        let after = self.parents.partition_point(|parent| parent.first <= local);
        self.parents.get(after.checked_sub(1)?)
    }

    /// The items of the folder numbered `parent`, as numbers in this batch.
    fn items_of(&self, parent: usize) -> std::ops::Range<u32> {
        let first = self.parents.get(parent).map_or(0, |parent| parent.first);
        let end = self
            .parents
            .get(parent + 1)
            .map_or(self.records.len() as u32, |next| next.first);
        first..end
    }

    fn item(&self, local: u32) -> Option<Item<'_>> {
        let record = self.records.get(local as usize)?;
        let name = self.bytes(record.name_at, usize::from(record.name_len));
        Some(Item {
            name,
            record,
            home: Home::Batch(self, local),
        })
    }
}

/// One item of a listing.
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    name: &'a [u8],
    record: &'a Record,
    home: Home<'a>,
}

/// Where an item is kept.
#[derive(Clone, Copy, Debug)]
enum Home<'a> {
    /// In a batch, by its number there.
    Batch(&'a Batch, u32),
    /// Nowhere yet: it was only just read, in this folder below the root.
    Folder(&'a Path),
}

/// An item that is asked about before it is added to a batch, if it ever is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lone<'a> {
    name: &'a [u8],
    record: Record,
    folder: &'a Path,
}

impl<'a> Lone<'a> {
    /// `name` in `folder` below the root.
    pub(crate) fn new(name: &'a [u8], about: &About, folder: &'a Path) -> Self {
        let name = name.get(..LONGEST).unwrap_or(name);
        Self {
            name,
            record: Record::new(name, 0, about, false),
            folder,
        }
    }

    /// The item.
    pub(crate) fn item(&self) -> Item<'_> {
        Item {
            name: self.name,
            record: &self.record,
            home: Home::Folder(self.folder),
        }
    }
}

impl<'a> Item<'a> {
    /// Its name.
    pub fn name(&self) -> &'a [u8] {
        self.name
    }

    /// Its name as text; bytes that are none become a sign for that.
    pub fn text(&self) -> Cow<'a, str> {
        names::text(self.name())
    }

    /// Its extension as written; empty for folders and names without one.
    pub fn extension(&self) -> &'a [u8] {
        self.name()
            .get(usize::from(self.record.extension)..)
            .unwrap_or_default()
    }

    fn flag(&self, flag: u8) -> bool {
        self.record.flags & flag != 0
    }

    /// Whether it is a folder, or a link to one.
    pub fn is_folder(&self) -> bool {
        self.flag(flag::FOLDER)
    }

    /// Whether it is a link.
    pub fn is_link(&self) -> bool {
        self.flag(flag::LINK)
    }

    /// Whether it is a link to nothing.
    pub fn is_broken(&self) -> bool {
        self.mode() & kind::MASK == kind::LINK
    }

    /// Whether it is not to be shown: by its name, or as it is marked.
    pub fn is_hidden(&self) -> bool {
        self.flag(flag::HIDDEN)
    }

    /// Whether a folder between the root and it is hidden.
    pub(crate) fn is_inside_hidden(&self) -> bool {
        self.flag(flag::INSIDE_HIDDEN)
    }

    /// Whether it may be run.
    pub fn is_program(&self) -> bool {
        is_program(self.mode(), self.is_folder())
    }

    /// Whether it is what programs leave behind rather than what a person made: a backup copy, a
    /// socket, a device.
    pub fn is_system(&self) -> bool {
        self.flag(flag::SYSTEM)
            || self.special().is_some()
            || self.name().ends_with(b"~")
            || self.extension().eq_ignore_ascii_case(b"bak")
    }

    /// What it is called when it is neither file nor folder.
    pub fn special(&self) -> Option<&'static str> {
        match self.mode() & kind::MASK {
            kind::SOCKET => Some("Socket"),
            kind::PIPE => Some("Pipe"),
            kind::BLOCKS => Some("Block device"),
            kind::CHARACTERS => Some("Character device"),
            _ => None,
        }
    }

    /// What kind of thing it is.
    pub fn kind(&self) -> Kind {
        self.record.kind
    }

    /// Its length in bytes; 0 for a folder.
    pub fn size(&self) -> u64 {
        self.record.size
    }

    /// Its type and permissions.
    pub fn mode(&self) -> u32 {
        u32::from(self.record.mode)
    }

    /// Its owner's number; `u32::MAX` when not known.
    pub fn owner(&self) -> u32 {
        self.record.owner
    }

    /// When it changed, in nanoseconds since 1970.
    pub fn modified(&self) -> Option<i64> {
        known(self.record.modified)
    }

    /// When it was made.
    pub fn created(&self) -> Option<i64> {
        known(self.record.created)
    }

    /// When it was last read.
    pub fn accessed(&self) -> Option<i64> {
        known(self.record.accessed)
    }

    /// The folder it is in, below the listing's root.
    pub fn folder(&self) -> &'a Path {
        match self.home {
            Home::Folder(folder) => folder,
            Home::Batch(batch, local) => batch
                .parent_of(local)
                .map_or(Path::new(""), |parent| batch.parent_path(parent)),
        }
    }

    /// Folders between the root and it.
    pub fn depth(&self) -> u16 {
        match self.home {
            Home::Folder(folder) => depth(folder),
            Home::Batch(batch, local) => batch.parent_of(local).map_or(0, |parent| parent.depth),
        }
    }

    fn placed(&self) -> Option<&'a Path> {
        let Home::Batch(batch, local) = self.home else {
            return None;
        };
        batch
            .places
            .as_ref()?
            .get(local as usize)
            .map(PathBuf::as_path)
    }

    /// Its path, in a listing of `root`.
    pub fn path(&self, root: &Path) -> PathBuf {
        if let Some(place) = self.placed() {
            return place.to_path_buf();
        }
        let below = self.folder();
        let name = names::os(self.name());
        let mut path = PathBuf::with_capacity(
            root.as_os_str().len() + below.as_os_str().len() + name.len() + 2,
        );
        path.push(root);
        path.push(below);
        path.push(name);
        path
    }
}

fn known(time: i64) -> Option<i64> {
    (time != NO_TIME).then_some(time)
}

/// Everything read of one place so far.
#[derive(Clone, Debug)]
pub struct Listing {
    root: Arc<Path>,
    batches: Vec<Arc<Batch>>,
    /// The number of each batch's first item.
    starts: Vec<u32>,
    total: u32,
    /// Items known to be gone from the disk, until the place is read again.
    gone: Arc<Marks>,
}

impl Listing {
    /// An empty one of `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            batches: Vec::new(),
            starts: Vec::new(),
            total: 0,
            gone: Arc::default(),
        }
    }

    /// The place it is of.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Item numbers are below this, gone ones included.
    pub fn end(&self) -> u32 {
        self.total
    }

    /// Whether it has no items.
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Adds what was read next.
    pub fn push(&mut self, batch: impl Into<Arc<Batch>>) {
        let batch = batch.into();
        let Some(total) = self.total.checked_add(batch.len() as u32) else {
            return;
        };
        self.starts.push(self.total);
        self.batches.push(batch);
        self.total = total;
    }

    /// The item with this number, unless it is gone.
    pub fn item(&self, id: u32) -> Option<Item<'_>> {
        if self.gone.has(id) {
            return None;
        }
        let (batch, local) = self.locate(id)?;
        batch.item(local)
    }

    fn locate(&self, id: u32) -> Option<(&Batch, u32)> {
        let at = self
            .starts
            .partition_point(|&start| start <= id)
            .checked_sub(1)?;
        Some((self.batches.get(at)?, id - self.starts.get(at)?))
    }

    /// The path of the item with this number.
    pub fn path(&self, id: u32) -> Option<PathBuf> {
        Some(self.item(id)?.path(&self.root))
    }

    /// Calls `each` with every item that has a number in `ids`, in order. Faster than asking for
    /// them one by one.
    pub fn each<'a>(&'a self, ids: std::ops::Range<u32>, mut each: impl FnMut(u32, Item<'a>)) {
        for (batch, &start) in self.batches.iter().zip(&self.starts) {
            let end = start + batch.len() as u32;
            for id in ids.start.max(start)..ids.end.min(end) {
                if let Some(item) = batch.item(id - start).filter(|_| !self.gone.has(id)) {
                    each(id, item);
                }
            }
        }
    }

    /// Which items each folder holds, by the folder's path below the root.
    pub fn folders(&self) -> Folders<'_> {
        let mut by_path = HashMap::new();
        for (batch, &start) in self.batches.iter().zip(&self.starts) {
            for (at, parent) in batch.parents.iter().enumerate() {
                let items = batch.items_of(at);
                by_path.insert(
                    batch.parent_path(parent),
                    start + items.start..start + items.end,
                );
            }
        }
        Folders {
            listing: self,
            by_path,
        }
    }

    /// The numbers of the items at `paths`; ones that are not here are left out.
    pub fn find<'p>(&self, paths: impl IntoIterator<Item = &'p Path>) -> Vec<u32> {
        // By folder first: many items of one folder are then found in one pass over it.
        let mut wanted: HashMap<&Path, Vec<&OsStr>> = HashMap::new();
        let mut whole: HashSet<&Path> = HashSet::new();
        for path in paths {
            whole.insert(path);
            let below = path.strip_prefix(&self.root).ok();
            if let Some((folder, name)) =
                below.and_then(|below| below.parent().zip(below.file_name()))
            {
                wanted.entry(folder).or_default().push(name);
            }
        }
        let mut found = Vec::new();
        if self.batches.iter().any(|batch| batch.places.is_some()) {
            self.each(0..self.total, |id, item| {
                found.extend(
                    item.placed()
                        .filter(|place| whole.contains(place))
                        .map(|_| id),
                );
            });
            return found;
        }
        if wanted.is_empty() {
            return found;
        }
        let folders = self.folders();
        for (folder, names) in wanted {
            let Some(items) = folders.by_path.get(folder).cloned() else {
                continue;
            };
            if names.len() < 8 {
                self.each(items, |id, item| {
                    let name = item.name();
                    found.extend(
                        names
                            .iter()
                            .any(|n| n.as_encoded_bytes() == name)
                            .then_some(id),
                    );
                });
            } else {
                let names: HashSet<&[u8]> =
                    names.iter().map(|name| name.as_encoded_bytes()).collect();
                self.each(items, |id, item| {
                    found.extend(names.contains(item.name()).then_some(id));
                });
            }
        }
        found.sort_unstable();
        found
    }

    /// Marks as gone the items at `paths` and everything below them, which were removed or moved
    /// away. True when there was any.
    pub fn forget(&mut self, paths: &[PathBuf]) -> bool {
        // A set: many files are thrown away at once, out of as many folders.
        let below: HashSet<&Path> = paths
            .iter()
            .filter_map(|path| path.strip_prefix(&self.root).ok())
            .collect();
        let is_placed = self.batches.iter().any(|batch| batch.places.is_some());
        if below.is_empty() && !is_placed {
            return false;
        }
        let mut gone = self.find(paths.iter().map(PathBuf::as_path));
        for (batch, &start) in self.batches.iter().zip(&self.starts) {
            for (at, parent) in batch.parents.iter().enumerate() {
                let path = batch.parent_path(parent);
                if path.ancestors().any(|above| below.contains(above)) {
                    let items = batch.items_of(at);
                    gone.extend(start + items.start..start + items.end);
                }
            }
        }
        let before = self.gone.len();
        Arc::make_mut(&mut self.gone).extend(gone);
        self.gone.len() > before
    }

    /// Puts what was read of folders, each named by its path below the root, in place of what was
    /// known of them. Item numbers after them change. Those that were not known are added; returns
    /// false when that is so of all. Many at a time: each call goes through all folders once.
    pub fn replace(&mut self, read: &[(PathBuf, Arc<Batch>)]) -> bool {
        // Of one that was read twice the later counts.
        let mut new: HashMap<&Path, &Arc<Batch>> =
            read.iter().map(|(below, new)| (&**below, new)).collect();
        let mut known = HashMap::new();
        for (at, old) in self.batches.iter().enumerate() {
            if let [only] = &*old.parents
                && let Some(new) = new.remove(old.parent_path(only))
            {
                known.insert(at, new);
            }
        }
        if !known.is_empty() {
            let fresh = Self::new(&self.root);
            self.rebuild(fresh, |at, old| {
                Some(Arc::clone(known.get(&at).copied().unwrap_or(old)))
            });
        }
        for (below, _) in read {
            if let Some(new) = new.remove(&**below) {
                self.push(Arc::clone(new));
            }
        }
        !known.is_empty()
    }

    /// Puts what was read of the root in place of everything but the folders below it that `keep`
    /// names by their path there: those stay until they are read again themselves. Item numbers
    /// change.
    pub fn begin_again(&mut self, root: impl Into<Arc<Batch>>, keep: impl Fn(&Path) -> bool) {
        let mut fresh = Self::new(&self.root);
        fresh.push(root);
        let mut kept = HashSet::new();
        self.rebuild(fresh, |_, batch| {
            let [only] = &*batch.parents else {
                return None;
            };
            let below = batch.parent_path(only);
            // A walk may have read one in several pieces.
            let stays = below != Path::new("") && keep(below) && kept.insert(below.to_path_buf());
            stays.then(|| Arc::clone(batch))
        });
    }

    /// Adds to `fresh` what `now` makes of each batch and its place, and has that be the listing.
    /// What is known to be gone from one that stays the same is still gone.
    fn rebuild(
        &mut self,
        mut fresh: Self,
        mut now: impl FnMut(usize, &Arc<Batch>) -> Option<Arc<Batch>>,
    ) {
        let mut gone = Marks::new();
        for (at, (old, &start)) in self.batches.iter().zip(&self.starts).enumerate() {
            let Some(batch) = now(at, old) else { continue };
            if !self.gone.is_empty() && Arc::ptr_eq(old, &batch) {
                let items = 0..batch.len() as u32;
                let items = items.filter(|item| self.gone.has(start + item));
                gone.extend(items.map(|item| fresh.total + item));
            }
            fresh.push(batch);
        }
        fresh.gone = Arc::new(gone);
        *self = fresh;
    }

    /// Bytes it takes in memory.
    pub fn memory(&self) -> usize {
        let of = |batch: &Batch| {
            batch.names.len() + size_of_val(&*batch.records) + size_of_val(&*batch.parents)
        };
        self.batches.iter().map(|batch| of(batch)).sum()
    }
}

/// The folders of a listing, to look items up by. See [`Listing::folders`].
#[derive(Debug)]
pub struct Folders<'a> {
    listing: &'a Listing,
    by_path: HashMap<&'a Path, std::ops::Range<u32>>,
}

impl Folders<'_> {
    /// The numbers of the items in the folder `below` the root, when it was read.
    pub fn items(&self, below: &Path) -> Option<std::ops::Range<u32>> {
        self.by_path.get(below).cloned()
    }

    /// The numbers of the items in the folder that is itself the item `id`.
    pub fn inside(&self, id: u32) -> Option<std::ops::Range<u32>> {
        let item = self.listing.item(id).filter(Item::is_folder)?;
        self.items(&item.folder().join(names::os(item.name())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use maia_testkit::{Dice, cases};
    use std::collections::BTreeSet;

    fn sample() -> Listing {
        let mut listing = Listing::new(Path::new("/r"));
        let mut builder = Builder::top();
        builder.item(b"a", &About::made_up(true, 0, None));
        builder.item(b"Photo.JPG", &About::made_up(false, 5, Some(7)));
        listing.push(builder.finish());
        builder.folder(Path::new("a"), false);
        builder.item(b"b", &About::made_up(true, 0, None));
        builder.item(b"x", &About::made_up(false, 1, None));
        listing.push(builder.finish());
        builder.folder(Path::new("a/b"), false);
        builder.item(b"x", &About::made_up(false, 2, None));
        listing.push(builder.finish());
        listing
    }

    #[test]
    fn a_record_stays_small() {
        assert_eq!(size_of::<Record>(), 48);
    }

    #[test]
    fn items_know_where_they_are() {
        let listing = sample();
        let paths: Vec<_> = (0..listing.end())
            .map(|id| listing.path(id).unwrap())
            .collect();
        assert_eq!(
            paths,
            ["/r/a", "/r/Photo.JPG", "/r/a/b", "/r/a/x", "/r/a/b/x"].map(PathBuf::from)
        );
        let photo = listing.item(1).unwrap();
        assert_eq!(
            (photo.extension(), photo.kind(), photo.size()),
            (&b"JPG"[..], Kind::Picture, 5)
        );
        assert_eq!((photo.modified(), photo.created()), (Some(7), None));
        assert_eq!(listing.item(4).unwrap().depth(), 2);
        assert!(listing.item(5).is_none());
        let folders = listing.folders();
        assert_eq!(
            (folders.inside(0), folders.inside(2), folders.inside(1)),
            (Some(2..4), Some(4..5), None)
        );
    }

    #[test]
    fn paths_are_found_again() {
        let listing = sample();
        let found = |paths: &[&str]| listing.find(paths.iter().map(Path::new));
        assert_eq!(found(&["/r/a/x", "/r/a", "/r/none", "/other/a"]), [0, 3]);
        let mut wide = Listing::new(Path::new("/w"));
        let mut builder = Builder::top();
        for n in 0..100 {
            builder.item(format!("f{n}").as_bytes(), &About::default());
        }
        wide.push(builder.finish());
        let paths: Vec<PathBuf> = (10..40).map(|n| format!("/w/f{n}").into()).collect();
        assert_eq!(
            wide.find(paths.iter().map(PathBuf::as_path)),
            (10..40).collect::<Vec<_>>()
        );
    }

    #[test]
    fn what_is_forgotten_takes_what_is_in_it() {
        let mut listing = sample();
        assert!(listing.forget(&["/r/a/b".into()]));
        let left: Vec<u32> = (0..listing.end())
            .filter(|&id| listing.item(id).is_some())
            .collect();
        assert_eq!(left, [0, 1, 3]);
        assert!(!listing.forget(&["/r/a/b".into(), "/elsewhere".into()]));
    }

    #[test]
    fn a_folder_is_read_again_in_place() {
        let mut listing = sample();
        let mut builder = Builder::default();
        builder.folder(Path::new("a"), false);
        builder.item(b"new", &About::default());
        assert!(listing.replace(&[("a".into(), builder.finish().into())]));
        assert_eq!(listing.end(), 4);
        assert_eq!(listing.path(2).unwrap(), Path::new("/r/a/new"));
        assert_eq!(listing.path(3).unwrap(), Path::new("/r/a/b/x"));
    }

    #[test]
    fn folders_read_again_together_are_what_they_are_one_by_one() {
        cases(300, |dice| {
            let read = |dice: &mut Dice| {
                let below = PathBuf::from(*dice.one_of(&["", "a", "a/a", "a/b", "b", "ab"]));
                let mut builder = Builder::default();
                builder.folder(&below, false);
                for name in dice.several(4, |dice| *dice.one_of(&["a", "b", "x", "y"])) {
                    builder.item(name.as_bytes(), &About::default());
                }
                (below, Arc::new(builder.finish()))
            };
            let mut together = Listing::new(Path::new("/r"));
            for (_, batch) in dice.several(8, read) {
                together.push(batch);
            }
            together.forget(&dice.several(3, |dice| {
                PathBuf::from(*dice.one_of(&["/r/a/x", "/r/b", "/r/a/a/y", "/r/x"]))
            }));
            let mut simple = together.clone();
            let before: Vec<PathBuf> = read_folders(&together);
            let new = dice.several(8, read);
            let moved = together.replace(&new);
            assert_eq!(moved, new.iter().any(|(below, _)| before.contains(below)));
            for one in &new {
                simple.replace(std::slice::from_ref(one));
            }
            let all = |listing: &Listing| {
                let ids = 0..listing.end();
                ids.map(|id| listing.item(id).and(listing.path(id)))
                    .collect::<Vec<_>>()
            };
            assert_eq!(all(&together), all(&simple));
            assert_eq!(read_folders(&together), read_folders(&simple));
        });
    }

    fn read_folders(listing: &Listing) -> Vec<PathBuf> {
        let all = listing.batches.iter();
        all.map(|batch| batch.parent_path(&batch.parents[0]).to_path_buf())
            .collect()
    }

    #[test]
    fn a_root_that_is_read_again_keeps_the_folders_that_are_named() {
        let mut listing = sample();
        let mut root = Builder::default();
        root.folder(Path::new(""), false);
        root.item(b"other", &About::default());
        listing.begin_again(root.finish(), |below| below == Path::new("a/b"));
        let paths: Vec<_> = (0..listing.end())
            .filter_map(|id| listing.path(id))
            .collect();
        assert_eq!(paths, [Path::new("/r/other"), Path::new("/r/a/b/x")]);
    }

    #[test]
    fn gone_is_what_is_at_or_below_a_path_and_nothing_else() {
        cases(300, |dice| {
            // Few names, so that folders are found inside each other and called alike.
            let path = |dice: &mut Dice| {
                let parts = (0..=dice.below(4)).map(|_| *dice.one_of(&["a", "ab", "b", "B"]));
                parts.collect::<PathBuf>()
            };
            let mut listing = Listing::new(Path::new("/r"));
            // Each folder is read once.
            let folders: BTreeSet<PathBuf> = dice.several(12, path).into_iter().collect();
            for folder in &folders {
                let mut builder = Builder::default();
                builder.folder(folder, false);
                for name in dice.several(4, |dice| *dice.one_of(&["a", "ab", "b", "x"])) {
                    builder.item(name.as_bytes(), &About::default());
                }
                listing.push(builder.finish());
            }
            let gone = dice.several(20, |dice| Path::new("/r").join(path(dice)));
            let all: Vec<PathBuf> = (0..listing.end())
                .filter_map(|id| listing.path(id))
                .collect();
            let went = |path: &PathBuf| gone.iter().any(|gone| path.starts_with(gone));
            assert_eq!(listing.forget(&gone), all.iter().any(went));
            for (id, path) in (0..).zip(&all) {
                assert_eq!(listing.item(id).is_none(), went(path), "{path:?}");
            }
        });
    }

    #[test]
    fn what_is_gone_stays_gone_when_another_folder_is_read_again() {
        let mut listing = sample();
        listing.forget(&["/r/Photo.JPG".into(), "/r/a/b/x".into(), "/r/a/x".into()]);
        let mut builder = Builder::default();
        builder.folder(Path::new("a"), false);
        builder.item(b"b", &About::made_up(true, 0, None));
        builder.item(b"new", &About::default());
        builder.item(b"x", &About::default());
        assert!(listing.replace(&[("a".into(), builder.finish().into())]));
        let left = |listing: &Listing| {
            let ids = 0..listing.end();
            let there = ids.filter(|&id| listing.item(id).is_some());
            there
                .map(|id| listing.path(id).unwrap())
                .collect::<Vec<_>>()
        };
        let all = ["/r/a", "/r/a/b", "/r/a/new", "/r/a/x"].map(PathBuf::from);
        assert_eq!(left(&listing), all);
        let mut root = Builder::default();
        root.folder(Path::new(""), false);
        root.item(b"a", &About::made_up(true, 0, None));
        listing.begin_again(root.finish(), |_| true);
        assert_eq!(left(&listing), all);
    }

    #[test]
    fn hidden_folders_hide_what_is_in_them() {
        let mut builder = Builder::default();
        builder.folder(Path::new("a/.git"), false);
        builder.item(b"x", &About::default());
        builder.folder(Path::new("a/b"), false);
        builder.item(b".x", &About::default());
        let marked = About {
            hidden: true,
            ..About::default()
        };
        builder.item(b"y", &marked);
        builder.folder(Path::new("a/marked"), true);
        builder.item(b"z", &About::default());
        let mut listing = Listing::new(Path::new("/"));
        listing.push(builder.finish());
        let of = |id| {
            listing
                .item(id)
                .map(|item| (item.is_hidden(), item.is_inside_hidden()))
        };
        let dots = maia_base::can::DOTS_HIDE;
        assert_eq!(of(0), Some((false, dots)));
        assert_eq!(of(1), Some((dots, false)));
        assert_eq!((of(2), of(3)), (Some((true, false)), Some((false, true))));
        assert_eq!(listing.path(1).unwrap(), Path::new("/a/b/.x"));
    }

    #[test]
    fn drives_are_where_they_say() {
        let mut builder = Builder::top();
        builder.placed(
            "Stick",
            "/run/media/u/STICK".into(),
            &About::made_up(true, 0, None),
        );
        let mut listing = Listing::new(Path::new("maia:computer"));
        listing.push(builder.finish());
        assert_eq!(listing.path(0).unwrap(), Path::new("/run/media/u/STICK"));
        assert_eq!(listing.find([Path::new("/run/media/u/STICK")]), [0]);
    }
}
