//! What of the desktop is Maia's here. An installer puts it among the programs, so all that is left
//! is which program opens folders, where a person may choose that.

use std::path::Path;
use std::sync::Arc;

use super::system::folders;
use crate::join::Standing;
use crate::mime::Catalogue;
use crate::place::{Folders, Session};
use crate::program::Program;
use crate::single::Door;

/// What the option for opening folders changes, for the person.
pub const FOLDERS: &str = folders::ABOUT;

/// What is said to who asks for the rest.
const INSTALLER: &str = "The installer of Maia does this on this system";

/// Maia as the program that opens folders.
#[derive(Clone, Debug)]
pub struct Joined(folders::Opening);

impl Joined {
    /// `None` where Maia does not do this.
    #[expect(clippy::needless_pass_by_value, reason = "it is kept on Linux")]
    pub fn new(
        program: Program,
        _: &Folders,
        _: &Session,
        catalogue: Arc<Catalogue>,
        _: &Path,
    ) -> Option<Self> {
        folders::Opening::new(program, catalogue.tools().clone()).map(Self)
    }

    /// How Maia stands now.
    pub fn standing(&self) -> Standing {
        Standing {
            default: self.0.is_on(),
            no_folders: self.0.why_not(),
            ..Standing::default()
        }
    }

    /// Never asked for.
    pub fn install(&self) -> Result<String, String> {
        Err(INSTALLER.into())
    }

    /// Never asked for.
    pub fn uninstall(&self) -> Result<String, String> {
        Err(INSTALLER.into())
    }

    /// Has folders open in Maia, or in what opened them before.
    pub fn open_folders(&self, on: bool) -> Result<String, String> {
        self.0.set(on)
    }

    /// Never asked for: which file to open or save is asked by the system.
    pub fn ask_for_files(&self, _: bool) -> Result<String, String> {
        Err("The system asks for files itself".into())
    }

    /// The installer sees to it, and what opens folders names no version.
    pub fn refresh(&self) {}
}

/// Nobody asks: a later launch is the only way to the window.
pub fn serve(_: &Session, _: Door) {}

/// What the desktop would start Maia for besides a window. There is nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {}

impl Service {
    /// `None`: no option starts one.
    pub fn of(_: &str) -> Option<Self> {
        None
    }

    /// Serves until the desktop has no more use for it.
    pub fn run(self, _: &Program, _: &Folders, _: &Session) -> Result<(), String> {
        match self {}
    }
}
