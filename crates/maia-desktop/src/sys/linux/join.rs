//! Maia among the applications of a freedesktop.org desktop.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use maia_base::say;

use super::install::Installer;
use super::manager;
use super::portal::{Routing, run_backend};
use crate::join::Standing;
use crate::mime::Catalogue;
use crate::place::{Folders, Session};
use crate::program::Program;
use crate::single::{Door, socket_path};

/// What the option for opening folders changes, for the person.
pub const FOLDERS: &str = "Also those that other programs want shown.";
/// The same in a few words.
pub const FOLDERS_SHORT: &str = "Also when another program or the desktop opens one";

/// Puts Maia in its place on the desktop and takes it away again. All of it reads and writes
/// files and may ask the bus, so it is for a worker; what comes back is words for the person.
#[derive(Clone, Debug)]
pub struct Joined {
    installer: Installer,
    routing: Routing,
}

impl Joined {
    /// One for `program`. `data` is Maia's own data folder. `None` where Maia does not do this.
    pub fn new(
        program: Program,
        folders: &Folders,
        session: &Session,
        catalogue: Arc<Catalogue>,
        data: &Path,
    ) -> Option<Self> {
        let memory = data.join("previous-file-chooser.json");
        let routing = Routing::new(folders, session, catalogue.tools(), memory);
        let (folders, session) = (folders.clone(), session.clone());
        let installer = Installer::new(program, folders, session, catalogue, routing.clone(), data);
        Some(Self { installer, routing })
    }

    /// How Maia stands now.
    pub fn standing(&self) -> Standing {
        Standing {
            installed: self.installer.is_installed(),
            default: self.installer.is_default(),
            picker: self.routing.is_on(),
            missing: self.routing.missing(),
            no_folders: None,
        }
    }

    /// Copies the program to the person's own programs and tells the menus about it.
    pub fn install(&self) -> Result<String, String> {
        self.installer.install()
    }

    /// Takes away what the others put there. Settings stay.
    pub fn uninstall(&self) -> Result<String, String> {
        self.installer.uninstall()
    }

    /// Has folders open in Maia, or in what opened them before.
    pub fn open_folders(&self, on: bool) -> Result<String, String> {
        if on {
            self.installer.set_default()
        } else {
            self.installer.unset_default()
        }
    }

    /// Has Maia ask which file to open or save for other programs, or gives that back.
    pub fn ask_for_files(&self, on: bool) -> Result<String, String> {
        let maia = self.installer.starts();
        let set = self.routing.set(on.then_some(maia.as_path()));
        set.map(Into::into).map_err(|error| say::error(&error))
    }

    /// Brings what an earlier version put there in step with this one, once after a start.
    pub fn refresh(&self) {
        self.installer.refresh();
    }
}

/// Lets other programs ask the window behind `door` to show files, for as long as Maia runs.
pub fn serve(session: &Session, door: Door) {
    if let Some(bus) = &session.bus {
        manager::serve(bus.clone(), door);
    }
}

/// What would tell the system which folders a window shows. There is never one: who wants a file
/// shown asks Maia itself, see [`serve`].
#[derive(Debug)]
pub enum Showing {}

impl Showing {
    /// `None`.
    pub fn new(_: Joined, _: Door) -> Option<Self> {
        None
    }

    /// Nobody can call it.
    pub fn note(&self, _: Vec<PathBuf>) {
        match *self {}
    }

    /// Nobody can call it.
    pub fn tell(&self) {
        match *self {}
    }
}

/// What the desktop starts Maia for besides a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    /// Answers programs that ask for a file.
    Dialogs,
    /// Answers programs that want files shown.
    Files,
}

impl Service {
    /// The one that is started with `option`.
    pub fn of(option: &str) -> Option<Self> {
        match option {
            "--portal" => Some(Self::Dialogs),
            "--fm1" => Some(Self::Files),
            _ => None,
        }
    }

    /// Serves until the desktop has no more use for it.
    pub fn run(self, maia: &Program, folders: &Folders, session: &Session) -> Result<(), String> {
        let bus = session.bus.as_deref().unwrap_or_default();
        let (ran, why) = match self {
            Self::Dialogs => (
                run_backend(bus, maia.starts()),
                "there is no session bus, or the portal's backend runs already",
            ),
            Self::Files => {
                let socket = socket_path(folders, session);
                let ran = manager::headless(bus, &socket, |request| {
                    manager::open_window(maia.starts(), &socket, request);
                });
                let why = "there is no session bus, or a window answers for files already";
                (ran, why)
            }
        };
        ran.then_some(()).ok_or_else(|| why.into())
    }
}
