//! Having the folders of other programs open in Maia, and the files they want shown. macOS keeps
//! that for each person. When Maia is thrown away, the Finder does it again by itself, so nothing
//! has to be taken off.
//!
//! What is opened comes to the window as an event of macOS, also when Maia has to be started for
//! it, and has nothing to do with [`Showing`].

use std::io;
use std::path::{Path, PathBuf};

use maia_base::files;
use maia_base::own::desktop::opening;
use maia_base::say;
use maia_base::tool::Tools;

use super::finder::{Finder, Got, Settings};
use crate::program::Program;
use crate::single::Door;

/// What the option for it changes, for the person.
pub(crate) const ABOUT: &str = "Files that other programs show in Finder, and folders they open. macOS 26 keeps folders for Finder. The desktop and the Dock stay with Finder.";

/// The same in a few words.
pub(crate) const SHORT: &str = "Also when another program shows a file in Finder";

/// What macOS calls Maia, as `packaging/macos/Info.plist` has it.
pub(super) const MAIA: &str = "io.github.yappologistic.Maia";
/// The file for what was there before, among Maia's own.
const KEPT: &str = "finder.json";
const NOT_INSTALLED: &str = "Move Maia to your Applications folder first.";

/// What decides which program opens folders.
#[derive(Clone, Debug)]
pub(crate) struct Opening {
    program: Program,
    tools: Tools,
    data: PathBuf,
}

impl Opening {
    /// For the Maia that runs, which keeps its own files in `data`.
    #[expect(clippy::unnecessary_wraps, reason = "other systems have none")]
    pub(crate) fn new(program: Program, tools: Tools, data: &Path) -> Option<Self> {
        Some(Self {
            program,
            tools,
            data: data.into(),
        })
    }

    /// The settings of the person, or why they are not to be had.
    fn finder<'a>(&self, kept: &'a Path) -> Result<Finder<'a, Real>, String> {
        let real = self.tools.reach_the_system();
        real.map_err(|why| say::error(&why))?;
        Ok(Finder {
            settings: Real,
            maia: MAIA,
            kept,
        })
    }

    fn kept(&self) -> PathBuf {
        self.data.join(KEPT)
    }

    /// Whether files are shown or folders open in Maia, also in another one than this.
    pub(crate) fn is_on(&self) -> bool {
        self.finder(&self.kept()).is_ok_and(|finder| finder.is_on())
    }

    /// Why this Maia cannot change it, when that is so. Any can turn it off.
    pub(crate) fn why_not(&self) -> Option<&'static str> {
        let is_there =
            self.tools.reach_the_system().is_ok() && installed(&self.program.file).is_some();
        (!is_there && !self.is_on()).then_some(NOT_INSTALLED)
    }

    /// Has other programs show and open in Maia, or in what did it before.
    pub(crate) fn set(&self, on: bool) -> Result<String, String> {
        let kept = self.kept();
        let finder = self.finder(&kept)?;
        // Two windows must not both write down what was there before.
        let _turn = files::turn(&self.data);
        if !on {
            finder.give_back().map_err(|why| say::error(&why))?;
            return Ok("Folders and files open as they did before Maia".into());
        }
        let bundle = installed(&self.program.file).ok_or(NOT_INSTALLED)?;
        // One that was just copied there may not be known yet.
        opening::register(bundle).map_err(|why| say::error(&why))?;
        Ok(match finder.take().map_err(|why| say::error(&why))? {
            Got::Both => "Other programs open folders and show files in Maia now",
            Got::Shows => {
                "Other programs show files in Maia now. This macOS always opens folders in Finder"
            }
        }
        .into())
    }
}

/// The application that `program` is in, when it is where it stays: not on a disk image, nor in
/// the place where macOS runs what was not moved out of the folder it was downloaded to.
pub(super) fn installed(program: &Path) -> Option<&Path> {
    let bundle = program.ancestors().nth(3)?;
    let is_bundle = bundle.extension().is_some_and(|it| it == "app")
        && program.strip_prefix(bundle).ok()?.parent()? == Path::new("Contents/MacOS");
    let is_passing = bundle.starts_with("/Volumes")
        || bundle
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation");
    (is_bundle && !is_passing).then_some(bundle)
}

/// The settings of the person.
#[derive(Debug)]
struct Real;

impl Settings for Real {
    fn viewer(&self) -> Option<String> {
        opening::viewer()
    }

    fn set_viewer(&self, id: Option<&str>) -> io::Result<()> {
        opening::set_viewer(id)
    }

    fn opener(&self) -> Option<String> {
        opening::opener(opening::FOLDER)
    }

    fn set_opener(&self, id: &str) -> io::Result<()> {
        opening::set_opener(opening::FOLDER, id)
    }

    fn knows(&self, id: &str) -> bool {
        opening::is_installed(id)
    }
}

/// What would tell the system which folders a window shows. There is never one: macOS does not ask.
#[derive(Debug)]
pub(crate) enum Showing {}

impl Showing {
    /// `None`: what is to be shown comes to the window by itself.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;

    #[test]
    fn only_an_application_that_stays_can_have_it() {
        let of = |path: &str| installed(Path::new(path)).map(|it| it.display().to_string());
        for (path, bundle) in [
            (
                "/Applications/Maia.app/Contents/MacOS/maia",
                Some("/Applications/Maia.app"),
            ),
            (
                "/Users/me/Applications/My Maia.app/Contents/MacOS/maia",
                Some("/Users/me/Applications/My Maia.app"),
            ),
            ("/Volumes/Maia/Maia.app/Contents/MacOS/maia", None),
            (
                "/private/var/folders/x/T/AppTranslocation/1-2/d/Maia.app/Contents/MacOS/maia",
                None,
            ),
            ("/Users/me/maia/target/debug/maia", None),
            ("/Applications/Maia.app/Contents/Resources/maia", None),
            ("/maia", None),
        ] {
            assert_eq!(of(path).as_deref(), bundle, "{path}");
        }
    }

    #[test]
    fn a_test_never_reaches_the_settings_of_the_person() {
        let at = folder("folders-tools");
        let program = Program {
            file: "/Applications/Maia.app/Contents/MacOS/maia".into(),
            image: None,
            search: vec![],
        };
        let opening = Opening::new(program, Tools::stand_ins(&at), &at).unwrap();
        assert!(!opening.is_on() && opening.why_not().is_some());
        assert!(opening.set(true).is_err() && opening.set(false).is_err());
        assert!(!at.join(KEPT).exists());
    }
}
