//! Having the folders of other programs open in Maia. Only the Maia that its installer put there
//! can do it: the uninstaller beside it gives them back, also when Maia itself does not start.

use std::io;
use std::path::{Path, PathBuf};

use maia_base::own::registry::{Registry, programs_changed};
use maia_base::say;
use maia_base::tool::Tools;

use crate::program::Program;
use crate::sys::openers::{Keys, Openers};

/// What the option for it changes, for the person.
pub(crate) const ABOUT: &str =
    "Folders and drives that other programs open, and the keys Win+E. Explorer stays for the rest.";

/// Where the installer writes down what it installed.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia";
/// Whom it names there.
const PUBLISHER: &str = "yappologistic";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const NOT_INSTALLED: &str = "Only for a Maia from the installer: its uninstaller gives folders back to Explorer, whatever becomes of Maia.";

/// What decides which program opens folders.
#[derive(Clone, Debug)]
pub(crate) struct Opening {
    program: Program,
    tools: Tools,
}

impl Opening {
    /// For the Maia that runs.
    #[expect(clippy::unnecessary_wraps, reason = "other systems have none")]
    pub(crate) fn new(program: Program, tools: Tools) -> Option<Self> {
        Some(Self { program, tools })
    }

    /// What changes it, or why this Maia cannot.
    fn openers(&self) -> Result<Openers<Registry>, String> {
        let real = self.tools.reach_the_system();
        real.map_err(|why| say::error(&why))?;
        let installed = installed(&Registry::own(), &self.program.file);
        let installed = installed.map_err(|why| say::error(&why))?;
        let program = installed.ok_or(NOT_INSTALLED)?;
        Ok(Openers::new(Registry::own(), &program))
    }

    /// Whether folders open in Maia.
    pub(crate) fn is_on(&self) -> bool {
        let openers = self.openers();
        openers.is_ok_and(|openers| openers.is_on().unwrap_or_default())
    }

    /// Why this Maia cannot have it, when that is so.
    pub(crate) fn why_not(&self) -> Option<&'static str> {
        self.openers().is_err().then_some(NOT_INSTALLED)
    }

    /// Has folders open in Maia, or in what opened them before.
    pub(crate) fn set(&self, on: bool) -> Result<String, String> {
        let openers = self.openers()?;
        let done = if on {
            openers.take()
        } else {
            openers.give_back()
        };
        programs_changed();
        done.map_err(|why| say::error(&why))?;
        Ok(if on {
            "Folders open in Maia now"
        } else {
            "Folders open as they did before Maia"
        }
        .into())
    }
}

/// The path of the installed Maia as the uninstaller knows it, when it is the one at `running` and
/// the uninstaller is there and of its version. An older one would give nothing back.
fn installed(keys: &Registry, running: &Path) -> io::Result<Option<String>> {
    let text = |name| keys.text(ENTRY, name);
    if text("Publisher")?.as_deref() != Some(PUBLISHER)
        || text("DisplayVersion")?.as_deref() != Some(VERSION)
    {
        return Ok(None);
    }
    let Some(folder) = text("InstallLocation")?.map(PathBuf::from) else {
        return Ok(None);
    };
    let program = folder.join("maia.exe");
    let is_it = folder.join("uninstall.exe").is_file()
        && matches!((program.canonicalize(), running.canonicalize()), (Ok(one), Ok(other)) if one == other);
    Ok(program.to_str().filter(|_| is_it).map(Into::into))
}

impl Keys for Registry {
    fn has(&self, key: &str) -> io::Result<bool> {
        self.has(key)
    }

    fn has_everybody(&self, key: &str) -> io::Result<bool> {
        Self::everybodys().has(key)
    }

    fn text_everybody(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        Self::everybodys().text(key, name)
    }

    fn is_file(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    fn text(&self, key: &str, name: &str) -> io::Result<Option<String>> {
        self.text(key, name)
    }

    fn number(&self, key: &str, name: &str) -> io::Result<Option<u32>> {
        self.number(key, name)
    }

    fn set_text(&self, key: &str, name: &str, text: &str) -> io::Result<()> {
        self.set_text(key, name, text)
    }

    fn set_number(&self, key: &str, name: &str, number: u32) -> io::Result<()> {
        self.set_number(key, name, number)
    }

    fn copy_value(&self, from: &str, to: &str) -> io::Result<()> {
        self.copy_value(from, to)
    }

    fn unset(&self, key: &str, name: &str) -> io::Result<()> {
        self.unset(key, name)
    }

    fn copy(&self, from: &str, to: &str) -> io::Result<()> {
        self.copy(from, to)
    }

    fn rename(&self, folder: &str, from: &str, to: &str) -> io::Result<()> {
        self.rename(folder, from, to)
    }

    fn remove(&self, key: &str) -> io::Result<()> {
        self.remove(key)
    }

    fn remove_empty(&self, key: &str) -> io::Result<bool> {
        self.remove_empty(key)
    }

    fn flush(&self, key: &str) {
        // Where the disk does not take it, Windows tries again by itself a little later.
        let _ = self.flush(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::folder;

    #[test]
    fn real_keys_are_as_they_were_after_they_were_given_back() {
        let at = folder("folders");
        let keys = || Registry::in_file(&at.join("keys")).unwrap();
        let open = r"Software\Classes\Directory\shell\open\command";
        let program = at.join("theirs.exe");
        std::fs::write(&program, "").unwrap();
        let theirs = format!("\"{}\" \"%1\"", program.display());
        let shell = r"Software\Classes\Directory\shell";
        for before in [None, Some(theirs)] {
            // Others stand before and behind the names that Maia uses.
            let beside = ["Code", "Maiz", "zip"].map(|name| format!(r"{shell}\{name}\command"));
            for verb in beside.iter().filter(|_| before.is_some()) {
                keys().set_text(verb, "", verb).unwrap();
            }
            if let Some(theirs) = &before {
                keys().set_text(open, "", theirs).unwrap();
                keys().set_text(shell, "", "open").unwrap();
            }
            let openers = Openers::new(keys(), r"C:\Maia\maia.exe");
            openers.take().unwrap();
            openers.take().unwrap();
            assert!(openers.is_on().unwrap());
            let now = keys().text(open, "").unwrap().unwrap();
            assert_eq!(now, r#""C:\Maia\maia.exe" "%1""#);
            openers.give_back().unwrap();
            assert!(!openers.is_on().unwrap());
            for verb in &beside {
                let still = keys().text(verb, "").unwrap();
                assert_eq!(still.as_ref(), before.as_ref().map(|_| verb));
            }
            assert_eq!(keys().text(open, "").unwrap(), before);
            let leads = keys().text(shell, "").unwrap();
            assert_eq!(leads.as_deref(), before.as_ref().map(|_| "open"));
            // Nothing had been there but this.
            assert!(keys().has(r"Software\Classes").unwrap());
            assert!(!keys().has(r"Software\Classes\Drive").unwrap());
            assert!(!keys().has(r"Software\Classes\CLSID").unwrap());
            assert!(!keys().has(crate::sys::openers::KEPT).unwrap());
            assert_eq!(keys().has(shell).unwrap(), before.is_some());
        }
    }

    #[test]
    fn only_the_installed_maia_with_its_uninstaller_can_have_it() {
        let at = folder("folders-installed");
        let keys = Registry::in_file(&at.join("keys")).unwrap();
        let program = at.join("maia.exe");
        std::fs::write(&program, "").unwrap();
        std::fs::write(at.join("other.exe"), "").unwrap();
        let found = |running: &str| installed(&keys, &at.join(running)).unwrap();
        assert_eq!(found("maia.exe"), None);
        keys.set_text(ENTRY, "Publisher", PUBLISHER).unwrap();
        keys.set_text(ENTRY, "DisplayVersion", VERSION).unwrap();
        keys.set_text(ENTRY, "InstallLocation", at.to_str().unwrap())
            .unwrap();
        assert_eq!(found("maia.exe"), None, "nothing could give it back");
        std::fs::write(at.join("uninstall.exe"), "").unwrap();
        assert_eq!(found("maia.exe").as_deref(), program.to_str());
        assert_eq!(found("other.exe"), None);
        keys.set_text(ENTRY, "DisplayVersion", "0.0.1").unwrap();
        assert_eq!(found("maia.exe"), None, "that one knows nothing of this");
    }

    #[test]
    fn a_test_never_reaches_the_keys_of_the_person() {
        let at = folder("folders-tools");
        let program = Program {
            file: at.join("maia.exe"),
            image: None,
            search: vec![],
        };
        let opening = Opening::new(program, Tools::stand_ins(&at)).unwrap();
        assert!(!opening.is_on() && opening.why_not().is_some());
        assert!(opening.set(true).is_err() && opening.set(false).is_err());
    }
}
