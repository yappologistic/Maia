use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use maia_base::Wake;
use maia_base::files::read_start;
use maia_base::folder::Kind;
use maia_base::paths::with_slashes;
use maia_base::work::{Cancel, CancelOnDrop, lock, start};
use maia_fs::walk::{Folder, Options, on_virtual};

use super::{Hit, MAX_BYTES, MAX_MATCHES, Matcher, PER_FILE, Query, TODO_TAGS, hits_in, todo_tag};
use crate::gather::{Files, Opener, gather};
use crate::project;
use crate::read::{BLOCK, Buffer, is_binary};
use crate::rules::{FileFilter, Ignore, Rules, above};

/// What a search found in one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileHits {
    /// The file.
    pub path: PathBuf,
    /// Its path from the root of the search.
    pub relative: String,
    /// The first [`PER_FILE`] matching lines; none of a binary file.
    pub hits: Vec<Hit>,
    /// Matching lines in the file, kept or not.
    pub total: usize,
    /// It is not text.
    pub binary: bool,
    /// How many of the kept lines carry each of [`TODO_TAGS`], when those are looked for.
    pub tags: [u32; TODO_TAGS.len()],
}

/// Where a search looks.
#[derive(Clone, Debug)]
pub struct Place {
    /// The folder it begins in.
    pub folder: PathBuf,
    /// Look through the whole project `folder` is in.
    pub project: bool,
    /// The person's home folder, which is no project of the folders in it.
    pub home: PathBuf,
    /// The person's own ignore file for every repository (`git/ignore` in the folder for
    /// settings).
    pub ignore: Option<PathBuf>,
}

#[derive(Debug, Default)]
struct Shared {
    results: Mutex<Results>,
    root: OnceLock<PathBuf>,
    searched: AtomicUsize,
    capped: AtomicBool,
    done: AtomicBool,
}

/// A search in progress. Dropping it stops it.
#[derive(Debug)]
pub struct Search {
    shared: Arc<Shared>,
    _stop: CancelOnDrop,
}

impl Search {
    /// Starts looking. An expression that can't be read is an error at once, in words; so is
    /// nothing to look for, with none.
    pub fn start(place: Place, query: &Query, wake: Wake) -> Result<Self, String> {
        let text = query.text.trim();
        let wanted = || Matcher::new(text, query.case, query.word, query.regex);
        let (matcher, also) = match (query.todo, text) {
            (true, "") => (Matcher::todo(), None),
            (true, _) => (Matcher::todo(), Some(wanted()?)),
            (false, _) => (wanted()?, None),
        };
        let task = Task {
            matcher,
            also,
            filter: FileFilter::parse(&query.files),
            todo: query.todo,
            all: query.all,
            cancel: Cancel::new(),
            shared: Arc::default(),
            wake,
        };
        let search = Self {
            shared: Arc::clone(&task.shared),
            _stop: CancelOnDrop(task.cancel.clone()),
        };
        start("code-search", move || task.run(&place)).ok_or("No thread to search with")?;
        Ok(search)
    }

    /// What was found since the last call. Files come in path order, so they go behind those
    /// taken before.
    pub fn take(&self) -> Vec<FileHits> {
        std::mem::take(&mut lock(&self.shared.results).ready)
    }

    /// Whether everything was looked at, or enough was found. Ask before the last
    /// [`take`](Self::take).
    pub fn done(&self) -> bool {
        self.shared.done.load(std::sync::atomic::Ordering::Acquire)
    }

    /// The folder it looks through, once that is known.
    pub fn root(&self) -> Option<&Path> {
        self.shared.root.get().map(PathBuf::as_path)
    }

    /// Files looked into so far.
    pub fn searched(&self) -> usize {
        self.shared.searched.load(Relaxed)
    }

    /// Whether it stopped at [`MAX_MATCHES`] lines.
    pub fn capped(&self) -> bool {
        self.shared.capped.load(Relaxed)
    }
}

/// Puts what the threads find back in order, and keeps the first [`MAX_MATCHES`] lines: the same
/// ones on every run.
#[derive(Debug, Default)]
struct Results {
    /// In order, to be taken.
    ready: Vec<FileHits>,
    /// The handful to come next.
    next: usize,
    /// Handfuls that were through before an earlier one.
    early: BTreeMap<usize, Vec<FileHits>>,
    /// Lines in `ready` and before, and with those in `early`.
    lines: usize,
    all_lines: usize,
}

/// What a file counts for: a binary one is listed without its lines.
fn weight(file: &FileHits) -> usize {
    file.hits.len().max(1)
}

impl Results {
    /// Takes in a handful. True when something is ready that was not.
    fn add(&mut self, handful: usize, found: Vec<FileHits>) -> bool {
        self.all_lines += found.iter().map(weight).sum::<usize>();
        self.early.insert(handful, found);
        let before = self.ready.len();
        while let Some(found) = self.early.remove(&self.next) {
            self.next += 1;
            for mut file in found {
                let room = MAX_MATCHES.saturating_sub(self.lines);
                if room == 0 {
                    break;
                }
                file.hits.truncate(room);
                self.lines += weight(&file);
                self.ready.push(file);
            }
        }
        self.ready.len() > before
    }
}

struct Task {
    matcher: Matcher,
    also: Option<Matcher>,
    filter: FileFilter,
    todo: bool,
    all: bool,
    cancel: Cancel,
    shared: Arc<Shared>,
    wake: Wake,
}

impl Task {
    fn run(&self, place: &Place) {
        let root = if place.project {
            project::root(&place.folder, &place.home)
        } else {
            place.folder.clone()
        };
        let _ = self.shared.root.set(root.clone());
        self.wake.wake();
        if !on_virtual(&root)
            && let Ok(files) = self.list(&root, place)
        {
            self.look(&root, &files);
        }
        self.shared
            .done
            .store(true, std::sync::atomic::Ordering::Release);
        self.wake.wake();
    }

    fn list(&self, root: &Path, place: &Place) -> io::Result<Files> {
        let ignore = match project::git_root(root, &place.home) {
            Some(repository) if !self.all => above(root, &repository, place.ignore.as_deref()),
            _ => Ignore::default(),
        };
        let options = Options {
            hidden: self.all,
            other_disks: false,
            ..Options::default()
        };
        gather(
            root,
            &options,
            &self.cancel,
            ignore,
            |folder, ignore, wanted| self.choose(folder, ignore, wanted),
        )
    }

    /// The files of a folder that are looked into, and the rules for the folders in it.
    fn choose(&self, folder: &mut Folder<'_>, ignore: &Ignore, wanted: &mut Vec<usize>) -> Ignore {
        let mut ignore = ignore.clone();
        if !self.all && folder.names.has(b".gitignore") {
            let rules = Rules::read(&folder.path.join(".gitignore"));
            ignore = ignore.with(folder.path, rules);
        }
        // Rules and filters are written with this between names on every system.
        let path = folder.path.as_os_str().as_encoded_bytes();
        let mut path = with_slashes(path).into_owned();
        if !path.ends_with(b"/") {
            path.push(b'/');
        }
        let start = path.len();
        let below = start - folder.below_root().as_os_str().len();
        let below = if folder.depth == 0 { start } else { below - 1 };
        for at in 0..folder.names.len() {
            let what = folder.names.what(at);
            let is_folder = what == Kind::Folder;
            if !is_folder && what != Kind::File {
                continue;
            }
            let name = folder.names.name(at);
            path.truncate(start);
            path.extend_from_slice(name);
            let left_out = name == b".git"
                || (!self.all && (folder.names.is_private(at) || ignore.ignores(&path, is_folder)));
            if is_folder && left_out {
                folder.skip(at);
            } else if !is_folder
                && !left_out
                && self
                    .filter
                    .accepts(path.get(below..).unwrap_or_default(), name)
            {
                wanted.push(at);
            }
        }
        ignore
    }

    fn look(&self, root: &Path, files: &Files) {
        files.read(
            &self.cancel,
            |buffer: &mut Buffer, handful, range, opener| {
                let last = range.end == files.len();
                let mut found = Vec::new();
                for at in range {
                    if self.cancel.is_cancelled() {
                        return false;
                    }
                    if let Some(file) = self.file(root, files, at, opener, buffer) {
                        found.push(file);
                    }
                    self.shared.searched.fetch_add(1, Relaxed);
                }
                let mut results = lock(&self.shared.results);
                let new = results.add(handful, found);
                let enough =
                    results.all_lines > MAX_MATCHES || (results.all_lines == MAX_MATCHES && !last);
                drop(results);
                if enough {
                    self.shared.capped.store(true, Relaxed);
                }
                if new {
                    self.wake.wake();
                }
                !enough
            },
        );
    }

    /// Looks into one file. `None` when nothing matches, or it is not looked into.
    fn file(
        &self,
        root: &Path,
        files: &Files,
        at: usize,
        opener: &mut Opener<'_>,
        buffer: &mut Buffer,
    ) -> Option<FileHits> {
        buffer.clear();
        let mut file = opener.open(at).ok()?;
        let whole = buffer.fill(&mut file, BLOCK).ok()?;
        let binary = is_binary(buffer.bytes());
        if binary && !self.all {
            return None;
        }
        if !whole {
            let about = file.metadata().ok()?;
            let size = usize::try_from(about.len()).unwrap_or(usize::MAX);
            // A file that grows meanwhile is read as far as is looked at.
            if size > MAX_BYTES || !buffer.fill(&mut file, size.max(BLOCK) + 1).ok()? {
                return None;
            }
        }
        if !self.matcher.may_match(buffer.bytes()) {
            return None;
        }
        let text: Cow<'_, str> = String::from_utf8_lossy(buffer.bytes());
        let limit = if binary { 0 } else { PER_FILE };
        let (hits, total) = hits_in(&text, &self.matcher, self.also.as_ref(), limit);
        if total == 0 {
            return None;
        }
        let mut tags = [0; TODO_TAGS.len()];
        if self.todo {
            for (which, _) in hits.iter().filter_map(|hit| todo_tag(&hit.text)) {
                if let Some(count) = tags.get_mut(which) {
                    *count += 1;
                }
            }
        }
        let path = files.path(at);
        Some(FileHits {
            relative: project::relative(&path, root),
            path,
            hits,
            total,
            binary,
            tags,
        })
    }
}

/// The text a search saw in the file at `path`, for colouring its lines: a line in the middle of a
/// long comment is only known as one from the top.
pub fn read_text(path: &Path) -> Option<String> {
    let bytes = read_start(path, MAX_BYTES as u64)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests;
