use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

use maia_base::files::read_start;
use maia_base::tool::Tools;

use super::entry::Entry;
use super::{Application, set_default};
use crate::mime::{Shape, Types};
use crate::place::{Folders, Session};
use crate::sys::linux::keyfile;

/// The most applications kept. A computer with everything a distribution has to offer comes to
/// some thousand.
const MOST: usize = 20_000;
/// How deep folders of entries go. One level is common.
const DEEPEST: usize = 6;
const LONGEST_LIST: u64 = 8 << 20;

/// Lists by type.
type Lists = HashMap<String, Vec<String>>;

/// One list of associations, with what counts as long as no list above says otherwise.
#[derive(Debug, Default)]
struct Level {
    defaults: Lists,
    added: Lists,
    removed: Lists,
    /// What the applications of the same folder say they open, from the folder's cache.
    declared: Lists,
}

/// The installed applications, and which of them open what.
#[derive(Debug, Default)]
pub struct Applications {
    by_id: HashMap<String, usize>,
    all: Vec<Application>,
    /// Most important first.
    levels: Vec<Level>,
}

impl Applications {
    /// Reads every entry and list. Blocks for some milliseconds.
    pub fn load(folders: &Folders, session: &Session, tools: &Tools) -> Self {
        let mut found = BTreeMap::new();
        // The person's own entries come first and stand for the system's of the same name.
        for data in folders.all_data() {
            let mut scan = Scan {
                session,
                tools,
                found: &mut found,
            };
            scan.folder(&data.join("applications"), "", 0);
        }
        let mut all: Vec<Application> = found.into_values().flatten().collect();
        all.sort_by_cached_key(|application| application.name.to_lowercase());
        let by_id = all
            .iter()
            .enumerate()
            .map(|(at, application)| (application.id.clone(), at))
            .collect();
        let levels = lists(folders, session)
            .into_iter()
            .map(|(path, cache)| Level::read(&path, cache.as_deref()))
            .collect();
        Self { by_id, all, levels }
    }

    /// Every application, by name.
    pub fn all(&self) -> &[Application] {
        &self.all
    }

    /// The application with this id.
    pub fn get(&self, id: &str) -> Option<&Application> {
        self.by_id.get(id).and_then(|&at| self.all.get(at))
    }

    /// The applications that open files of type `mime`, the default first: defaults, then what
    /// the person added, then what the applications say of themselves. The same for what the
    /// type is a kind of comes after, so a text editor is there for every source file.
    pub(crate) fn that_open(&self, mime: &str, types: &Types) -> Vec<&Application> {
        let mut found = Found {
            of: self,
            seen: HashSet::new(),
            out: Vec::new(),
        };
        let mut lineage = types.lineage(mime);
        if matches!(mime, "application/x-shellscript" | "application/json") {
            lineage.push("text/plain".into());
        }
        let family = mime.split('/').next().unwrap_or_default();
        for (nearness, one) in lineage.iter().enumerate() {
            found.of_type(one);
            if nearness == 0 {
                found.defaults(&format!("{family}/*"));
            }
        }
        found.out
    }

    /// The application that opens files of type `mime`.
    pub(crate) fn default_for(&self, mime: &str, types: &Types) -> Option<&Application> {
        self.that_open(mime, types).into_iter().next()
    }

    fn removed_above(&self, level: usize, mime: &str, id: &str) -> bool {
        let above = self.levels.get(..level).unwrap_or_default();
        let has = |level: &Level| {
            let removed = level.removed.get(mime);
            removed.is_some_and(|ids| ids.iter().any(|removed| removed == id))
        };
        above.iter().any(has)
    }
}

/// Applications being put in order for one type.
struct Found<'a> {
    of: &'a Applications,
    seen: HashSet<&'a str>,
    out: Vec<&'a Application>,
}

impl Found<'_> {
    fn add(&mut self, id: &str) {
        if let Some(application) = self.of.get(id)
            && self.seen.insert(&application.id)
        {
            self.out.push(application);
        }
    }

    fn defaults(&mut self, mime: &str) {
        for (at, level) in self.of.levels.iter().enumerate() {
            for id in level.defaults.get(mime).into_iter().flatten() {
                if !self.of.removed_above(at, mime, id) {
                    self.add(id);
                }
            }
        }
    }

    fn of_type(&mut self, mime: &str) {
        self.defaults(mime);
        for (at, level) in self.of.levels.iter().enumerate() {
            for id in level.added.get(mime).into_iter().flatten() {
                if !self.of.removed_above(at, mime, id) {
                    self.add(id);
                }
            }
            for id in level.declared.get(mime).into_iter().flatten() {
                if !self.of.removed_above(at + 1, mime, id) {
                    self.add(id);
                }
            }
        }
        // A folder without a cache, as the person's own often is.
        let everywhere = self.of.levels.len();
        for application in &self.of.all {
            if application.types.iter().any(|own| own == mime)
                && !self.of.removed_above(everywhere, mime, &application.id)
            {
                self.add(&application.id);
            }
        }
    }
}

/// The lists there may be, most important first, each with the cache of the applications in the
/// same folder: a desktop's own before the common one, settings before data.
fn lists(folders: &Folders, session: &Session) -> Vec<(PathBuf, Option<PathBuf>)> {
    let mut lists = Vec::new();
    let mut add = |folder: &Path, cache: Option<PathBuf>| {
        for desktop in &session.desktops {
            let name = format!("{}-mimeapps.list", desktop.to_lowercase());
            lists.push((folder.join(name), None));
        }
        lists.push((folder.join("mimeapps.list"), cache));
    };
    // The person's own first.
    for config in std::iter::once(&folders.config).chain(&folders.config_dirs) {
        add(config, None);
    }
    for data in folders.all_data() {
        let folder = data.join("applications");
        add(&folder, Some(folder.join("mimeinfo.cache")));
    }
    for data in folders.all_data() {
        lists.push((data.join("applications/defaults.list"), None));
    }
    lists
}

impl Level {
    fn read(path: &Path, cache: Option<&Path>) -> Self {
        let mut level = Self::default();
        let text = |path: &Path| {
            let bytes = read_start(path, LONGEST_LIST).unwrap_or_default();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        for (group, mime, ids) in keyfile::entries(&text(path)) {
            let lists = match group {
                "Default Applications" => &mut level.defaults,
                "Added Associations" => &mut level.added,
                "Removed Associations" => &mut level.removed,
                _ => continue,
            };
            let list = lists.entry(mime.to_owned()).or_default();
            list.extend(keyfile::list(ids));
        }
        for (group, mime, ids) in keyfile::entries(&cache.map(text).unwrap_or_default()) {
            if group == "MIME Cache" {
                level.declared.insert(mime.to_owned(), keyfile::list(ids));
            }
        }
        level
    }
}

/// Goes through folders of entries.
struct Scan<'a> {
    session: &'a Session,
    tools: &'a Tools,
    /// By id. `None` hides one of the same id that comes later.
    found: &'a mut BTreeMap<String, Option<Application>>,
}

impl Scan<'_> {
    /// `prefix` is the way here from the folder of applications: `kde/x.desktop` has the id
    /// `kde-x.desktop`.
    fn folder(&mut self, folder: &Path, prefix: &str, depth: usize) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let id = format!("{prefix}{name}");
            let path = entry.path();
            if name.ends_with(".desktop") {
                if self.found.len() < MOST && !self.found.contains_key(&id) {
                    let entry = Entry::read(&path, &id, self.session, self.tools);
                    let application = match entry {
                        Some(Entry::Application(application)) => Some(application),
                        Some(Entry::Link(_)) | None => None,
                    };
                    self.found.insert(id, application);
                }
            } else if depth < DEEPEST && path.is_dir() {
                self.folder(&path, &format!("{id}-"), depth + 1);
            }
        }
    }
}

/// The types and applications of this computer, read again when something was installed or the
/// person chose another default. Shared by whoever asks.
#[derive(Debug)]
pub struct Catalogue {
    folders: Folders,
    session: Session,
    tools: Tools,
    now: RwLock<Option<Read>>,
}

/// When a file changed, its number and its size: two changes may fall on one tick of the clock.
type Stamp = Option<(SystemTime, u64, u64)>;

#[derive(Debug, Clone)]
struct Read {
    types: Arc<Types>,
    applications: Arc<Applications>,
    of: Vec<Stamp>,
}

impl Catalogue {
    /// Nothing is read until it is asked for or [`Catalogue::refresh`] is called.
    pub fn new(folders: Folders, session: Session, tools: Tools) -> Self {
        Self {
            folders,
            session,
            tools,
            now: RwLock::new(None),
        }
    }

    /// What it looks for programs with.
    pub(crate) fn tools(&self) -> &Tools {
        &self.tools
    }

    /// The types. The first call blocks while everything is read.
    pub fn types(&self) -> Arc<Types> {
        self.now().types
    }

    /// The applications. The first call blocks while everything is read.
    pub fn applications(&self) -> Arc<Applications> {
        self.now().applications
    }

    /// The applications that open a file called `name`, the usual one first.
    pub fn programs_for(&self, name: &str) -> Vec<Application> {
        let now = self.now();
        let mime = now.types.of_name(name, Shape::File);
        let programs = now.applications.that_open(mime, &now.types);
        programs.into_iter().cloned().collect()
    }

    /// The application with this id.
    pub fn application(&self, id: &str) -> Option<Application> {
        self.now().applications.get(id).cloned()
    }

    /// Has files of type `mime` open with the application `id` from now on, for this person.
    pub fn always_open(&self, mime: &str, id: &str) -> io::Result<()> {
        let set = set_default(&self.folders, &self.session, id, mime);
        self.refresh();
        set
    }

    /// Reads again what changed on the disk since; true when something did. For a worker: at
    /// start, and when a menu of applications opens.
    pub fn refresh(&self) -> bool {
        let of = self.times();
        let before = self.read_lock();
        if before.as_ref().is_some_and(|read| read.of == of) {
            return false;
        }
        self.read(of);
        true
    }

    fn read_lock(&self) -> Option<Read> {
        let now = self.now.read();
        now.unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn now(&self) -> Read {
        self.read_lock().unwrap_or_else(|| self.read(self.times()))
    }

    fn read(&self, of: Vec<Stamp>) -> Read {
        // Held throughout, so two that ask at once do not both read everything.
        let mut now = self
            .now
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(read) = now.as_ref().filter(|read| read.of == of) {
            return read.clone();
        }
        let read = Read {
            types: Arc::new(Types::load(&self.folders)),
            applications: Arc::new(Applications::load(
                &self.folders,
                &self.session,
                &self.tools,
            )),
            of,
        };
        *now = Some(read.clone());
        read
    }

    /// When each file and folder that decides something was last changed.
    fn times(&self) -> Vec<Stamp> {
        let mut paths: Vec<PathBuf> = Vec::new();
        for data in self.folders.all_data() {
            paths.push(data.join("applications"));
            paths.push(data.join("mime/globs2"));
        }
        for (list, cache) in lists(&self.folders, &self.session) {
            paths.push(list);
            paths.extend(cache);
        }
        let stamp = |path: PathBuf| {
            let about = fs::metadata(path).ok()?;
            Some((about.modified().ok()?, about.ino(), about.len()))
        };
        paths.into_iter().map(stamp).collect()
    }
}
