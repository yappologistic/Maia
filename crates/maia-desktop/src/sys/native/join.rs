//! There is nothing to join: an installer puts Maia among the programs, and what opens folders is
//! not for a program to take. Neither of the types here can be made, so nobody calls what they
//! have.

use std::path::Path;
use std::sync::Arc;

use crate::join::Standing;
use crate::mime::Catalogue;
use crate::place::{Folders, Session};
use crate::program::Program;
use crate::single::Door;

/// What would put Maia in its place. There is never one.
#[derive(Clone, Debug)]
pub enum Joined {}

impl Joined {
    /// `None`: Maia does not do this here.
    pub fn new(_: Program, _: &Folders, _: &Session, _: Arc<Catalogue>, _: &Path) -> Option<Self> {
        None
    }

    /// How Maia stands now.
    pub fn standing(&self) -> Standing {
        match *self {}
    }

    /// Copies the program to the person's own programs.
    pub fn install(&self) -> Result<String, String> {
        match *self {}
    }

    /// Takes away what was put there.
    pub fn uninstall(&self) -> Result<String, String> {
        match *self {}
    }

    /// Has folders open in Maia.
    pub fn open_folders(&self, _: bool) -> Result<String, String> {
        match *self {}
    }

    /// Has Maia ask which file to open or save for other programs.
    pub fn ask_for_files(&self, _: bool) -> Result<String, String> {
        match *self {}
    }

    /// Brings what an earlier version put there in step with this one.
    pub fn refresh(&self) {
        match *self {}
    }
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
