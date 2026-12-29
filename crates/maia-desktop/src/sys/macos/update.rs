//! Maia replaces nothing that an installer put there. It says that a newer version is out, and
//! opens the page to get it from.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use maia_base::say;
use maia_base::tool::Tools;
use serde::Deserialize;

use super::shell::open_address;
use crate::program::Program;
use crate::update::fetch::Fetch;
use crate::update::{Release, State, Went};

/// How the files of a release for macOS end.
const INSTALLER: &str = ".dmg";

/// A file as an answer lists it.
#[derive(Deserialize)]
pub(crate) struct Listed {
    pub(crate) name: String,
    #[serde(rename = "browser_download_url")]
    pub(crate) address: String,
}

/// Whether a release has something for this system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Files(bool);

impl Files {
    pub(crate) fn of(mut files: impl Iterator<Item = Listed>) -> Self {
        Self(files.any(|file| file.name.ends_with(INSTALLER)))
    }

    pub(crate) fn are_complete(&self) -> bool {
        self.0
    }
}

/// What opens the page of a release.
#[derive(Clone)]
pub(crate) struct Means {
    tools: Tools,
}

impl Means {
    pub(crate) fn new(_: Program, _: &Path, _: PathBuf, tools: Tools) -> Self {
        Self { tools }
    }

    pub(crate) fn apply(&self, release: Release, _: &Fetch, _: &dyn Fn(&str)) -> State {
        match open_address(&self.tools, &release.page()) {
            Ok(()) => State::Available(release),
            Err(why) => State::Failed(say::error(&why)),
        }
    }

    /// Never: a disk image is opened by the person.
    #[expect(
        clippy::unused_self,
        reason = "elsewhere it depends on how it was installed"
    )]
    pub(crate) fn replaces_itself(&self) -> bool {
        false
    }

    /// Never asked for: nothing was replaced, so there is nothing else to start.
    #[expect(clippy::unused_self, reason = "elsewhere it is a new version")]
    pub(crate) fn start_again(&self) -> Result<(), String> {
        Err("No other version is in place".into())
    }
}

/// Never asked for: `can::UPDATE_ON_LEAVING`.
pub(crate) fn finish(_: &[OsString]) -> Result<(), String> {
    Err("Nothing is left to do".into())
}

/// How the last one went, where that is known only later.
pub(crate) fn outcome(_: &Path, _: &str) -> Option<Went> {
    None
}
