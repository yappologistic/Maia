//! What could go to make room on a disk: build output, installed packages, what tools downloaded,
//! thumbnails and the trash, each with its size, to be chosen from.
//!
//! What is chosen is deleted for good, since a trash on the same disk would free nothing. So the
//! list holds only what comes back by itself and the trash, and just before anything goes each
//! folder is looked at again: it must be the very one that was found, still marked as what it was
//! taken for, and nothing may be mounted there. What does not pass stays.

mod find;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use maia_base::meant::Meant;
use maia_base::the_bin;
use maia_base::words::BIN;
use maia_base::work::{Cancel, CancelOnDrop, start};
use maia_base::{Wake, paths, say};

use crate::builds::Build;
use crate::disks::{self, Day};
use crate::sized::sized;
pub use find::{Found, Places, Thing, What, find, reach};

/// What a cache of a tool is below.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Above {
    /// The folder for caches.
    Cache,
    /// The home folder.
    Home,
}

/// A kind of thing that can go. They stand in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// What a build wrote.
    Builds,
    /// What a package manager installed into a project.
    Packages,
    /// What tools keep of their downloads.
    Caches,
    /// Small pictures of files.
    Thumbnails,
    /// What was thrown away.
    Trash,
}

impl Group {
    /// What it is called.
    pub fn title(self) -> &'static str {
        match self {
            Self::Builds => "Build output",
            Self::Packages => "Installed packages",
            Self::Caches => "Download caches",
            Self::Thumbnails => "Thumbnails",
            Self::Trash => BIN,
        }
    }

    /// What deleting it means.
    pub fn then(self) -> &'static str {
        match self {
            Self::Builds => "a build makes it again",
            Self::Packages => "an install brings them back",
            Self::Caches => "downloaded again when needed",
            Self::Thumbnails => "made again as pictures are shown",
            Self::Trash => "gone for good",
        }
    }

    /// Whether it is chosen from the start: it comes back without anyone asking for it.
    fn is_chosen_at_first(self) -> bool {
        matches!(self, Self::Builds | Self::Caches | Self::Thumbnails)
    }
}

impl From<Build> for Group {
    fn from(build: Build) -> Self {
        match build {
            Build::NodePackages | Build::PythonEnvironment | Build::PythonTestEnvironments => {
                Self::Packages
            }
            _ => Self::Builds,
        }
    }
}

/// Something that could go.
#[derive(Clone, Debug)]
pub struct Part {
    /// What was found.
    pub found: Found,
    /// Bytes in it, once added up.
    pub size: Option<u64>,
    /// Whether it is chosen to go.
    pub chosen: bool,
}

impl Part {
    /// What its row says: the path, or what a cache is.
    pub fn name(&self) -> String {
        match self.found.what {
            What::Cache(name) => name.into(),
            _ => paths::short(&self.found.path),
        }
    }

    /// What is said after it: what made it, where a cache is, how much is in a trash.
    pub fn note(&self) -> String {
        match &self.found.what {
            What::Build { build, .. } => build.title().into(),
            What::Cache(_) => paths::short(&self.found.path),
            What::Thumbnails => String::new(),
            What::Trash(things) => say::count(things.len(), "item", "items"),
        }
    }
}

/// The parts of one kind.
#[derive(Clone, Debug)]
pub struct Section {
    /// The kind.
    pub group: Group,
    /// Its parts, the biggest first once all are added up.
    pub parts: Vec<Part>,
    /// Whether the parts have rows of their own.
    pub open: bool,
}

impl Section {
    /// What is in it and what deleting it means, in a line.
    pub fn text(&self) -> String {
        let named = |parts: &[Part]| parts.iter().map(Part::name).collect::<Vec<_>>().join(", ");
        let holds = match (self.group, self.parts.as_slice()) {
            (Group::Trash, parts) => parts.iter().map(Part::note).collect::<Vec<_>>().join(", "),
            (Group::Caches, [a, b, c, more @ ..]) if !more.is_empty() => {
                let first = [a, b, c].map(Part::name).join(", ");
                format!("{first} and {} more", say::number(more.len() as u64))
            }
            (Group::Caches | Group::Thumbnails, parts) => named(parts),
            (_, [only]) => only.name(),
            (_, parts) => say::count(parts.len(), "folder", "folders"),
        };
        format!("{holds} · {}", self.group.then())
    }

    /// Bytes in it as far as they are known.
    pub fn size(&self) -> u64 {
        self.parts.iter().filter_map(|part| part.size).sum()
    }
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A section.
    Section(usize),
    /// A part of an open one.
    Part(usize, usize),
    /// The way to the search for copies: which copy to keep is for the person to say.
    Copies,
}

/// What a delete is given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Going {
    /// What to delete. Of a trash only the things that were in it when it was looked at, each with
    /// its note of where it came from: what was thrown away since was never shown.
    pub things: Vec<Meant>,
    /// Bytes in them.
    pub size: u64,
    /// How many were chosen but stay, because they are no longer what was found.
    pub changed: usize,
}

enum News {
    Days(Vec<Day>),
    Found(Found),
    Size(PathBuf, u64),
}

/// The list of what could go, found on a thread. Dropping it stops the search.
pub struct FreeUp {
    root: PathBuf,
    wake: Wake,
    news: Option<Receiver<News>>,
    going: Option<Receiver<Going>>,
    sections: Vec<Section>,
    days: Vec<Day>,
    cursor: usize,
    /// Bytes a delete is about to free.
    freeing: Option<u64>,
    _stop: CancelOnDrop,
}

impl FreeUp {
    /// Looks for what could go below `root`. `places` is asked on the thread, for finding the
    /// trash of every disk reads the mounts; `book` is the record of [`disks`].
    pub fn start(
        root: PathBuf,
        places: impl FnOnce() -> Places + Send + 'static,
        book: PathBuf,
        wake: Wake,
    ) -> Self {
        let (tell, news) = channel();
        let cancel = Cancel::new();
        let (theirs, from, waker) = (cancel.clone(), root.clone(), wake.clone());
        start("free up", move || {
            look(&from, &places(), &book, tell, &waker, &theirs);
        });
        Self {
            root,
            wake,
            news: Some(news),
            going: None,
            sections: Vec::new(),
            days: Vec::new(),
            cursor: 0,
            freeing: None,
            _stop: CancelOnDrop(cancel),
        }
    }

    /// Takes in what is new; true when something is.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Some(news) = &self.news {
            match news.try_recv() {
                Ok(news) => self.take(news),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.news = None;
                    self.end();
                }
            }
            changed = true;
        }
        changed
    }

    fn take(&mut self, news: News) {
        match news {
            News::Days(days) => self.days = days,
            News::Found(found) => {
                let group = found.group();
                let at = self
                    .sections
                    .partition_point(|section| section.group < group);
                if self
                    .sections
                    .get(at)
                    .is_none_or(|section| section.group != group)
                {
                    // The cursor stays on its row.
                    let on = self.key(self.cursor);
                    let section = Section {
                        group,
                        parts: Vec::new(),
                        open: false,
                    };
                    self.sections.insert(at, section);
                    self.put_cursor_on(on);
                }
                if let Some(section) = self.sections.get_mut(at) {
                    section.parts.push(Part {
                        chosen: group.is_chosen_at_first() && found.is_certain(),
                        found,
                        size: None,
                    });
                }
            }
            News::Size(path, size) => {
                // The newest are at the end, and those are sized last.
                let parts = self
                    .sections
                    .iter_mut()
                    .flat_map(|section| &mut section.parts);
                if let Some(part) = parts.rev().find(|part| part.found.path == path) {
                    part.size = Some(size);
                }
            }
        }
    }

    /// Everything is found and added up: the biggest come first, and an empty trash goes.
    fn end(&mut self) {
        let on = self.key(self.cursor);
        for section in &mut self.sections {
            let by_size = |part: &Part| (std::cmp::Reverse(part.size), part.found.path.clone());
            section.parts.sort_by_cached_key(by_size);
        }
        self.sections
            .retain(|section| section.group != Group::Trash || section.size() > 0);
        self.put_cursor_on(on);
    }

    /// What stands in a row, to find it again when the rows move.
    fn key(&self, row: usize) -> Option<(Group, Option<PathBuf>)> {
        match self.rows().get(row)? {
            Row::Section(at) => Some((self.sections.get(*at)?.group, None)),
            Row::Part(at, part) => {
                let section = self.sections.get(*at)?;
                Some((
                    section.group,
                    Some(section.parts.get(*part)?.found.path.clone()),
                ))
            }
            Row::Copies => None,
        }
    }

    fn put_cursor_on(&mut self, key: Option<(Group, Option<PathBuf>)>) {
        let last = self.rows().len().saturating_sub(1);
        self.cursor = match key {
            Some(key) => (0..=last)
                .find(|&row| self.key(row).as_ref() == Some(&key))
                .unwrap_or(0),
            None => self.cursor.min(last),
        };
    }

    /// Where it looks.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What was found, by kind.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The readings of this disk, for [`disks::chart`].
    pub fn days(&self) -> &[Day] {
        &self.days
    }

    /// The rows from top to bottom.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::with_capacity(self.sections.len() + 1);
        for (at, section) in self.sections.iter().enumerate() {
            rows.push(Row::Section(at));
            if section.open && section.parts.len() > 1 {
                rows.extend((0..section.parts.len()).map(|part| Row::Part(at, part)));
            }
        }
        if !self.is_looking() {
            rows.push(Row::Copies);
        }
        rows
    }

    /// The row with the cursor.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Puts the cursor on a row, or on the last one.
    pub fn select(&mut self, row: usize) {
        self.cursor = row.min(self.rows().len().saturating_sub(1));
    }

    /// Whether more may turn up.
    pub fn is_looking(&self) -> bool {
        self.news.is_some()
    }

    fn parts(&self) -> impl Iterator<Item = &Part> {
        self.sections.iter().flat_map(|section| &section.parts)
    }

    /// Bytes in what is chosen.
    pub fn chosen(&self) -> u64 {
        let chosen = self.parts().filter(|part| part.chosen);
        chosen.filter_map(|part| part.size).sum()
    }

    /// Bytes in all that was found.
    pub fn found(&self) -> u64 {
        self.sections.iter().map(Section::size).sum()
    }

    /// Whether something is chosen, all of it is added up and no delete is under way.
    pub fn is_ready(&self) -> bool {
        let mut chosen = self.parts().filter(|part| part.chosen).peekable();
        self.freeing.is_none() && chosen.peek().is_some() && chosen.all(|part| part.size.is_some())
    }

    /// Chooses what is in a row or clears it. A section is all of its parts at once.
    pub fn toggle(&mut self, row: Row) {
        match row {
            Row::Section(at) => {
                if let Some(section) = self.sections.get_mut(at) {
                    let all = section.parts.iter().all(|part| part.chosen);
                    for part in &mut section.parts {
                        part.chosen = !all;
                    }
                }
            }
            Row::Part(at, part) => {
                let section = self.sections.get_mut(at);
                if let Some(part) = section.and_then(|section| section.parts.get_mut(part)) {
                    part.chosen = !part.chosen;
                }
            }
            Row::Copies => {}
        }
    }

    /// Gives the parts of a row's section rows of their own, or takes these away. The cursor goes
    /// to the section. One with a single part has nothing to open.
    pub fn open(&mut self, row: Row, open: bool) {
        let (Row::Section(at) | Row::Part(at, _)) = row else {
            return;
        };
        let section = self.sections.get_mut(at);
        if let Some(section) = section.filter(|section| section.parts.len() > 1) {
            section.open = open;
            let on = section.group;
            self.put_cursor_on(Some((on, None)));
        }
    }

    /// What to ask before [`go`](Self::go).
    pub fn question(&self) -> String {
        let mut chosen = self.parts().filter(|part| part.chosen);
        let then = if chosen.any(|part| part.found.group() == Group::Trash) {
            concat!("What is in ", the_bin!(), " can't be brought back.")
        } else {
            "A build, an install or a download makes it again."
        };
        format!("Delete {} for good? {then}", say::size(self.chosen()))
    }

    /// Takes what is chosen off the list and has it looked at once more, on a thread.
    /// [`going`](Self::going) then says what to delete.
    pub fn go(&mut self) {
        if !self.is_ready() {
            return;
        }
        self.freeing = Some(self.chosen());
        let mut chosen = Vec::new();
        for section in &mut self.sections {
            let parts = std::mem::take(&mut section.parts);
            let (go, stay): (Vec<Part>, Vec<Part>) =
                parts.into_iter().partition(|part| part.chosen);
            section.parts = stay;
            chosen.extend(go);
        }
        self.sections.retain(|section| !section.parts.is_empty());
        self.select(self.cursor);
        let (tell, going) = channel();
        let wake = self.wake.clone();
        start("free up check", move || {
            if tell.send(checked(&chosen)).is_ok() {
                wake.wake();
            }
        });
        self.going = Some(going);
    }

    /// What to delete now, once, after [`go`](Self::go). Hand it on at once: the less time after
    /// the last look, the better.
    pub fn going(&mut self) -> Option<Going> {
        let going = self.going.as_ref()?.try_recv().ok()?;
        self.going = None;
        self.freeing = Some(going.size);
        Some(going)
    }

    /// The delete ended, and the disk's free space was read again.
    pub fn is_freed(&mut self) {
        self.freeing = None;
    }

    /// How it stands, in a line.
    pub fn status(&self) -> String {
        let count = self.parts().count();
        let counting = self.parts().filter(|part| part.size.is_none()).count();
        if let Some(size) = self.freeing {
            format!("Freeing {}…", say::size(size))
        } else if self.is_looking() && count == 0 {
            "Looking for what can go…".into()
        } else if self.is_looking() && counting < count {
            format!("Looking… {} found", say::number(count as u64))
        } else if self.is_looking() {
            format!("Counting {}…", say::count(counting, "folder", "folders"))
        } else if count == 0 {
            "Nothing here that comes back by itself".into()
        } else if self.chosen() == 0 {
            format!("{} found, none chosen", say::size(self.found()))
        } else {
            let (chosen, found) = (say::size(self.chosen()), say::size(self.found()));
            format!("{chosen} chosen of {found}")
        }
    }
}

/// The search, on its thread.
fn look(
    root: &Path,
    places: &Places,
    book: &Path,
    tell: Sender<News>,
    wake: &Wake,
    cancel: &Cancel,
) {
    let _ = tell.send(News::Days(disks::days(book, &disks::top(root))));
    wake.wake();
    sized(tell, wake, cancel, News::Size, |tell| {
        find(root, places, cancel, |found| {
            tell(found.path.clone(), News::Found(found));
        });
    });
}

/// What of the chosen is still what was found.
fn checked(chosen: &[Part]) -> Going {
    let mut going = Going::default();
    for part in chosen {
        let paths = part.found.still_there();
        if paths.is_empty() {
            going.changed += 1;
        } else {
            going.size += part.size.unwrap_or(0);
            going.things.extend(Meant::all(paths));
        }
    }
    going
}

#[cfg(test)]
mod tests;
