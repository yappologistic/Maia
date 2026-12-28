//! Folders open in Finder, and that is not for a program to change.

use maia_base::tool::Tools;

use crate::program::Program;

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
