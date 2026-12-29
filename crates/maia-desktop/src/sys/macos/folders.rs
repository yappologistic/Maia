//! Folders open in Finder, and that is not for a program to change.

use std::path::PathBuf;

use maia_base::tool::Tools;

use crate::program::Program;
use crate::single::Door;

/// Nobody reads it: there is no such option.
pub(crate) const ABOUT: &str = "";

/// What would decide which program opens folders. There is never one, so nobody calls what it has.
#[derive(Clone, Debug)]
pub(crate) enum Opening {}

impl Opening {
    /// `None`: Maia does not do this here.
    pub(crate) fn new(_: Program, _: Tools) -> Option<Self> {
        None
    }

    pub(crate) fn is_on(&self) -> bool {
        match *self {}
    }

    pub(crate) fn why_not(&self) -> Option<&'static str> {
        match *self {}
    }

    pub(crate) fn set(&self, _: bool) -> Result<String, String> {
        match *self {}
    }
}

/// What would tell the system which folders a window shows. There is never one.
#[derive(Debug)]
pub(crate) enum Showing {}

impl Showing {
    /// `None`: nobody asks for a file through Maia.
    pub(crate) fn new(_: Opening, _: Door) -> Option<Self> {
        None
    }

    pub(crate) fn note(&self, _: Vec<PathBuf>) {
        match *self {}
    }

    pub(crate) fn tell(&self) {
        match *self {}
    }
}
