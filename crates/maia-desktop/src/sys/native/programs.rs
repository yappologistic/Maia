//! Which programs open what, as the system says, and having it open files.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use maia_base::own::desktop::{Program, programs_for};
use maia_base::tool::Tools;
use maia_base::work::{self, lock};
use maia_base::{say, uri};

use super::system::shell;
use crate::mime::{Shape, Types};
use crate::place::{Folders, Session};

/// How long a menu waits for the system the first time it is asked about a kind of file. An answer
/// that comes later is there the next time.
const PATIENCE: Duration = Duration::from_millis(120);
/// Kinds of files whose programs are kept.
const MOST: usize = 64;

/// A program that opens files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Application {
    /// What the system knows it by.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Whether it belongs in a list of applications.
    pub listed: bool,
    /// The name of an icon in a theme. There are no themes.
    pub icon: String,
}

impl Application {
    /// What tells it from others of its name.
    pub(crate) fn origin(&self) -> String {
        shell::origin(Path::new(&self.id))
    }
}

impl From<Program> for Application {
    fn from(program: Program) -> Self {
        Self {
            id: program.id,
            name: program.name,
            listed: true,
            icon: String::new(),
        }
    }
}

/// The programs that are installed, as far as the system has a list of them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applications(Vec<Application>);

impl Applications {
    /// Every application, by name.
    pub fn all(&self) -> &[Application] {
        &self.0
    }
}

/// What opens files, by their ending.
type Known = HashMap<OsString, Vec<Application>>;

/// The types and the programs of this computer. Shared by whoever asks.
#[derive(Debug)]
pub struct Catalogue {
    folders: Folders,
    tools: Tools,
    types: OnceLock<Arc<Types>>,
    applications: Mutex<Option<Arc<Applications>>>,
    known: Arc<Mutex<Known>>,
}

impl Catalogue {
    /// Nothing is asked before somebody wants to know.
    pub fn new(folders: Folders, _: Session, tools: Tools) -> Self {
        Self {
            folders,
            tools,
            types: OnceLock::new(),
            applications: Mutex::default(),
            known: Arc::default(),
        }
    }

    /// The programs it asks.
    pub(crate) fn tools(&self) -> &Tools {
        &self.tools
    }

    /// The types.
    pub fn types(&self) -> Arc<Types> {
        let load = || Arc::new(Types::load(&self.folders));
        Arc::clone(self.types.get_or_init(load))
    }

    /// The applications. The first call reads a folder or two.
    pub fn applications(&self) -> Arc<Applications> {
        let mut now = lock(&self.applications);
        Arc::clone(now.get_or_insert_with(|| self.read()))
    }

    fn read(&self) -> Arc<Applications> {
        let is_asked = self.tools.reach_the_system().is_ok();
        let all = is_asked.then(|| shell::applications(&self.folders));
        Arc::new(Applications(all.unwrap_or_default()))
    }

    /// The programs that open a file called `name`, the usual one first.
    pub fn programs_for(&self, name: &str) -> Vec<Application> {
        let ending = Path::new(name).extension().unwrap_or_default();
        let ending = ending.to_ascii_lowercase();
        if let Some(known) = lock(&self.known).get(&ending) {
            return known.clone();
        }
        let (tell, told) = sync_channel(1);
        let (known, tools) = (Arc::clone(&self.known), self.tools.clone());
        // Some systems start a program to answer this, and a menu cannot wait for that.
        work::start("programs", move || {
            let programs = ask(&tools, &ending);
            let mut known = lock(&known);
            if known.len() >= MOST {
                known.clear();
            }
            known.insert(ending, programs.clone());
            drop(known);
            let _ = tell.send(programs);
        });
        told.recv_timeout(PATIENCE).unwrap_or_default()
    }

    /// The application with this id, one that was listed before.
    pub fn application(&self, id: &str) -> Option<Application> {
        let is_it = |one: &&Application| one.id == id;
        let known = lock(&self.known).values().flatten().find(is_it).cloned();
        known.or_else(|| self.applications().all().iter().find(is_it).cloned())
    }

    /// Asks again for all that was asked before; true when something changed. For a worker: at
    /// start, and when a menu of applications opens.
    pub fn refresh(&self) -> bool {
        let now = self.read();
        let before = lock(&self.applications).replace(Arc::clone(&now));
        let mut is_new = before != Some(now);
        let endings: Vec<OsString> = lock(&self.known).keys().cloned().collect();
        for ending in endings {
            let programs = ask(&self.tools, &ending);
            let before = lock(&self.known).insert(ending, programs.clone());
            is_new |= before != Some(programs);
        }
        is_new
    }

    /// Never asked for: what always opens a kind of file is for the person to say, in the
    /// settings of the system.
    pub fn always_open(&self, _: &str, _: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn ask(tools: &Tools, ending: &OsStr) -> Vec<Application> {
    if tools.reach_the_system().is_err() {
        return Vec::new();
    }
    programs_for(ending).into_iter().map(Into::into).collect()
}

/// What opening a file would do, for `maia --which`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    /// Its type in words.
    pub label: String,
    /// Its MIME type.
    pub mime: String,
    /// The name of the application.
    pub application: String,
    /// What the system knows it by.
    pub command: Vec<OsString>,
}

/// A program that a desktop entry from elsewhere starts. There are no such entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foreign {
    /// What it calls itself.
    pub name: String,
    /// What runs.
    pub command: String,
    /// The program.
    pub application: Application,
}

/// Has the system open files and start programs. What it starts outlives Maia. The system may ask
/// the person before it is back, so this is for a worker; an error is words for the person.
#[derive(Clone, Debug)]
pub struct Launcher {
    catalogue: Arc<Catalogue>,
    folders: Folders,
    tools: Tools,
}

impl Launcher {
    /// One that looks in `catalogue`.
    pub fn new(catalogue: Arc<Catalogue>, folders: Folders, _: Session, tools: Tools) -> Self {
        Self {
            catalogue,
            folders,
            tools,
        }
    }

    /// Opens `files` with `application`.
    pub fn launch(
        &self,
        application: &Application,
        files: &[PathBuf],
        _: Option<&Path>,
        _: Option<&str>,
    ) -> Result<(), String> {
        words(shell::open_with(&self.tools, &application.id, files))
    }

    /// Opens a file or folder with the program that is set for it.
    pub fn open(&self, path: &Path, _: Option<&str>) -> Result<(), String> {
        words(shell::open(&self.tools, path))
    }

    /// Never one: the system asks by itself before it starts what came from elsewhere.
    pub fn foreign(&self, _: &Path) -> Option<Foreign> {
        None
    }

    /// Opens a web page or a mail to write.
    pub fn open_address(&self, address: &str, token: Option<&str>) -> Result<(), String> {
        if let Some(path) = uri::to_path(address) {
            return self.open(&path, token);
        }
        words(shell::open_address(&self.tools, address))
    }

    /// Shows the system's own list of programs to open the file with.
    pub fn choose_program(&self, path: &Path) -> Result<(), String> {
        words(shell::choose_program(&self.tools, path))
    }

    /// Shows `path` in the file manager of the system, whichever program folders open in.
    pub fn show_in_system(&self, path: &Path) -> Result<(), String> {
        words(shell::show(&self.tools, path))
    }

    /// Shows the system's own dialog of what is known of `paths`.
    pub fn system_properties(&self, paths: &[PathBuf]) -> Result<(), String> {
        words(shell::properties(&self.tools, paths))
    }

    /// Starts the program at `path` with the rights of an administrator, after the system has asked.
    pub fn run_as_administrator(&self, path: &Path) -> Result<(), String> {
        words(shell::run_as_administrator(&self.tools, path))
    }

    /// What [`Launcher::open`] would do with `path`.
    pub fn describe(&self, path: &Path) -> Described {
        let types = self.catalogue.types();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let shape = Types::shape_of(path);
        let usual = match shape {
            Shape::Folder => None,
            Shape::File | Shape::Executable => {
                self.catalogue.programs_for(&name).into_iter().next()
            }
        };
        let usual = usual.unwrap_or_default();
        Described {
            label: types.label(&name, shape).into_owned(),
            mime: types.of_path(path).to_owned(),
            command: vec![usual.id.into(), path.into()],
            application: usual.name,
        }
    }

    /// Opens a terminal in `folder`.
    pub fn open_terminal(&self, folder: &Path, _: Option<&str>) -> Result<(), String> {
        words(shell::open_terminal(&self.tools, folder))
    }

    /// Runs `command` in a terminal opened in `folder`, which stays open when it is done.
    pub fn run_in_terminal(&self, folder: &Path, command: &[OsString]) -> Result<(), String> {
        words(shell::in_terminal(&self.tools, folder, command, true))
    }

    /// Runs `command` in a terminal opened in `folder`, which closes with it.
    pub(crate) fn open_in_terminal(
        &self,
        folder: &Path,
        command: &[OsString],
    ) -> Result<(), String> {
        words(shell::in_terminal(&self.tools, folder, command, false))
    }

    /// Where the person's files are.
    pub(crate) fn home(&self) -> &Path {
        &self.folders.home
    }

    /// Runs `command` in `folder` and lets it go.
    pub(crate) fn run_command(&self, folder: &Path, command: &[OsString]) -> Result<(), String> {
        let (program, arguments) = command.split_first().ok_or("There is nothing to run")?;
        let path = Path::new(program);
        let path = if path.is_absolute() {
            path.to_owned()
        } else {
            let name = program.to_str().unwrap_or_default();
            let found = self.tools.find(name);
            found.ok_or_else(|| format!("{name} is not installed"))?
        };
        words(shell::start(&self.tools, &path, arguments, folder))
    }

    /// Runs a program with files as its arguments, in the folder it is in.
    pub fn run_program(&self, program: &Path, files: &[PathBuf]) -> Result<(), String> {
        let folder = program.parent().unwrap_or(&self.folders.home);
        let files: Vec<OsString> = files.iter().map(OsString::from).collect();
        words(shell::run(&self.tools, program, &files, folder))
    }
}

fn words(done: io::Result<()>) -> Result<(), String> {
    done.map_err(|why| say::error(&why))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;

    #[test]
    fn what_was_asked_before_is_known_at_once() {
        let folders = Folders::below(&folder("programs"));
        let tools = Tools::stand_ins(Path::new("none"));
        let catalogue = Catalogue::new(folders, Session::bare(), tools);
        let one = Application {
            id: "one".into(),
            name: "One".into(),
            ..Application::default()
        };
        lock(&catalogue.known).insert("zzz".into(), vec![one.clone()]);
        assert_eq!(catalogue.programs_for("a.b.ZZZ"), slice(&one));
        assert_eq!(catalogue.application("one").as_ref(), Some(&one));
        assert!(catalogue.refresh(), "the system knows no such thing");
        assert_eq!(catalogue.programs_for("a.zzz"), []);
        assert_eq!(catalogue.application("one"), None);
        assert!(!catalogue.refresh());
    }

    fn slice(one: &Application) -> &[Application] {
        std::slice::from_ref(one)
    }
}
