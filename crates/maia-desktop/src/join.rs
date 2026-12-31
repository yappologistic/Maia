//! Being a part of the desktop: installed among its programs, the one that opens folders, and the
//! one that asks for files for other programs. `can::JOIN` says whether Maia does this itself; where
//! it does not, its installer did what there is to do. `can::OPEN_FOLDERS` says it of the folders alone.

pub use crate::sys::join::{FOLDERS, FOLDERS_SHORT, Joined, Service, Showing, serve};

/// How Maia stands to the desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    /// Whether the program that runs is the installed one.
    pub installed: bool,
    /// Whether folders open in it.
    pub default: bool,
    /// Whether it asks which file to open or save for other programs.
    pub picker: bool,
    /// What the desktop lacks for that.
    pub missing: Option<&'static str>,
    /// Why folders cannot open in this one.
    pub no_folders: Option<&'static str>,
}
