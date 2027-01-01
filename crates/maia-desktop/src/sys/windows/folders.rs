//! Having the folders of other programs open in Maia. Only the Maia that its installer put there
//! can turn it on: the uninstaller beside it gives them back, also when Maia itself does not start.
//! Any Maia can turn it off.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use maia_base::own::alone::Alone;
use maia_base::own::desktop::Shown;
use maia_base::own::registry::{Registry, programs_changed};
use maia_base::say;
use maia_base::tool::Tools;
use maia_base::work::lock;

use crate::program::Program;
use crate::single::{Ask, Door, Request};
use crate::sys::openers::{Keys, NAME, Openers};

/// What the option for it changes, for the person.
pub(crate) const ABOUT: &str = "Folders that other programs open, files they want shown, and Win+E, which Windows 11 26H2 may keep for Explorer. Explorer stays for the rest.";

/// The same in a few words.
pub(crate) const SHORT: &str = "Also when another program or the desktop opens one";

/// Where the installer writes down what it installed.
const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Maia";
/// Whom it names there.
const PUBLISHER: &str = "yappologistic";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const NOT_INSTALLED: &str = "Only for a Maia from the installer: its uninstaller gives folders back to Explorer, whatever becomes of Maia.";

/// What only one of them does at a time. The uninstaller knows it by this name too.
const CHANGING: &str = "io.github.yappologistic.Maia.folders";
/// How long one waits for another: it is done in less than a second.
const PATIENCE: Duration = Duration::from_secs(10);
const BUSY: &str = "Another Maia is changing what opens folders. Try again in a moment.";

/// What decides which program opens folders.
#[derive(Clone, Debug)]
pub(crate) struct Opening {
    program: Program,
    tools: Tools,
}

impl Opening {
    /// For the Maia that runs. What was there before is kept in the registry.
    #[expect(clippy::unnecessary_wraps, reason = "other systems have none")]
    pub(crate) fn new(program: Program, tools: Tools, _: &Path) -> Option<Self> {
        Some(Self { program, tools })
    }

    /// The keys of the person, or why they are not to be had.
    fn keys(&self) -> Result<Registry, String> {
        let real = self.tools.reach_the_system();
        real.map_err(|why| say::error(&why))?;
        Ok(Registry::own())
    }

    /// Whether folders open in Maia, also in another one than this.
    pub(crate) fn is_on(&self) -> bool {
        self.keys()
            .is_ok_and(|keys| is_on(keys, &self.program.file))
    }

    /// Why this Maia cannot change it, when that is so.
    pub(crate) fn why_not(&self) -> Option<&'static str> {
        match self.keys() {
            Ok(keys) => lacks(keys, &self.program.file),
            Err(_) => Some(NOT_INSTALLED),
        }
    }

    /// Has folders open in Maia, or in what opened them before.
    pub(crate) fn set(&self, on: bool) -> Result<String, String> {
        let keys = self.keys()?;
        // Also while it asks whether it is installed: the uninstaller may be at work.
        let alone = Alone::within(CHANGING, PATIENCE).map_err(|why| say::error(&why))?;
        let _alone = alone.ok_or(BUSY)?;
        let done = turn(keys, &self.program.file, on);
        programs_changed();
        done?;
        Ok(if on {
            "Folders open in Maia now"
        } else {
            "Folders open as they did before Maia"
        }
        .into())
    }
}

/// Has programs that want a file shown in its folder find the folders that a window shows. While
/// folders open in Maia, they would wait in vain for a window otherwise.
#[derive(Debug)]
pub(crate) struct Showing {
    opening: Opening,
    door: Door,
    /// What was last shown. It is only held to copy: the thread that draws takes it.
    folders: Mutex<Vec<PathBuf>>,
    /// What tells Windows of it while folders open in Maia. Whoever holds it may wait for Explorer.
    shown: Mutex<Option<Shown>>,
}

impl Showing {
    /// Files that are asked for come in at `door`.
    #[expect(clippy::unnecessary_wraps, reason = "other systems have none")]
    pub(crate) fn new(opening: Opening, door: Door) -> Option<Self> {
        Some(Self {
            opening,
            door,
            folders: Mutex::default(),
            shown: Mutex::default(),
        })
    }

    /// The window shows `folders` now.
    pub(crate) fn note(&self, folders: Vec<PathBuf>) {
        *lock(&self.folders) = folders;
    }

    /// Tells Windows of the folders that were noted last, when folders open in Maia now.
    pub(crate) fn tell(&self) {
        let is_on = self.opening.is_on();
        let mut shown = lock(&self.shown);
        if !is_on {
            *shown = None;
            return;
        }
        if shown.is_none() {
            let (door, opening) = (self.door.clone(), self.opening.clone());
            let show = move |files| {
                let ask = Ask::Show(files);
                door.hand(Request { ask, token: None });
            };
            // Without it folders open all the same.
            *shown = Shown::new(show, move || opening.is_on()).ok();
        }
        if let Some(shown) = &*shown {
            let folders = lock(&self.folders).clone();
            shown.set(&folders);
        }
    }
}

/// Whether folders open in a Maia, asked by the one at `running`.
fn is_on(keys: Registry, running: &Path) -> bool {
    openers(keys, running).is_on().unwrap_or_default()
}

/// What the Maia at `running` lacks to change it. What is on can be turned off by any, so nothing is
/// missing then.
fn lacks(keys: Registry, running: &Path) -> Option<&'static str> {
    let is_installed = matches!(installed(&keys, running), Ok(Some(_)));
    (!is_installed && !is_on(keys, running)).then_some(NOT_INSTALLED)
}

/// Turns it on, which only the installed Maia can, or off, which every Maia can: the installed one
/// may have lost its uninstaller, or be another one by now.
fn turn(keys: Registry, running: &Path, on: bool) -> Result<(), String> {
    let done = if on {
        let program = installed(&keys, running).map_err(|why| say::error(&why))?;
        Openers::new(keys, &program.ok_or(NOT_INSTALLED)?).take()
    } else {
        openers(keys, running).give_back()
    };
    done.map_err(|why| say::error(&why))
}

/// What gives folders back from the Maia that the installer put there, or from the one at `running`
/// where nobody knows of one.
fn openers(keys: Registry, running: &Path) -> Openers<Registry> {
    let known = keys.text(ENTRY, "InstallLocation").ok().flatten();
    let program = known.map_or_else(|| running.into(), |it| Path::new(&it).join(NAME));
    Openers::new(keys, &program.to_string_lossy())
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
    let program = folder.join(NAME);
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

    fn flush(&self, key: &str) -> io::Result<()> {
        self.flush(key)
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
    fn it_can_be_turned_off_whatever_became_of_the_installed_maia() {
        // The uninstaller is taken away, a newer Maia from the archive stands in its place, all of it
        // is gone and one from the archive runs somewhere else, or everything is as it was.
        for state in ["no uninstaller", "newer", "gone", "whole"] {
            let at = folder("folders-off");
            let keys = || Registry::in_file(&at.join("keys")).unwrap();
            let (program, uninstaller) = (at.join("maia.exe"), at.join("uninstall.exe"));
            for file in [&program, &uninstaller] {
                std::fs::write(file, "").unwrap();
            }
            keys().set_text(ENTRY, "Publisher", PUBLISHER).unwrap();
            keys().set_text(ENTRY, "DisplayVersion", VERSION).unwrap();
            let place = at.to_str().unwrap();
            keys().set_text(ENTRY, "InstallLocation", place).unwrap();
            assert!(!is_on(keys(), &program), "{state}");
            assert_eq!(lacks(keys(), &program), None, "{state}");
            turn(keys(), &program, true).unwrap();

            let mut running = program.clone();
            match state {
                "no uninstaller" => std::fs::remove_file(&uninstaller).unwrap(),
                "newer" => keys().set_text(ENTRY, "DisplayVersion", "0.0.1").unwrap(),
                "gone" => {
                    keys().remove(ENTRY).unwrap();
                    std::fs::remove_file(&program).unwrap();
                    running = at.join("unpacked").join("maia.exe");
                }
                _ => {}
            }
            assert!(is_on(keys(), &running), "{state}");
            assert_eq!(
                lacks(keys(), &running),
                None,
                "{state}: it can be turned off"
            );
            turn(keys(), &running, false).unwrap();
            assert!(!is_on(keys(), &running), "{state}");
            assert!(
                !keys().has(r"Software\Classes\Directory").unwrap(),
                "{state}"
            );
            // On again only where the uninstaller could give it back.
            let lacking = (state != "whole").then_some(NOT_INSTALLED);
            assert_eq!(lacks(keys(), &running), lacking, "{state}");
            assert_eq!(turn(keys(), &running, true).is_err(), state != "whole");
        }
    }

    #[test]
    fn the_window_goes_on_while_windows_is_told_of_its_folders() {
        let at = folder("folders-shown");
        let file = at.join("maia.exe");
        let (image, search) = (None, vec![]);
        let program = Program {
            file,
            image,
            search,
        };
        let opening = Opening::new(program, Tools::stand_ins(&at), &at).unwrap();
        let (door, _requests) = Door::new(maia_base::Wake::none());
        let showing = Showing::new(opening, door).unwrap();
        // Another thread is at it, and Explorer keeps it.
        let _kept = lock(&showing.shown);
        std::thread::scope(|threads| {
            let (noted, done) = std::sync::mpsc::channel();
            let showing = &showing;
            threads.spawn(move || {
                showing.note(vec![at]);
                noted.send(()).unwrap();
            });
            done.recv_timeout(Duration::from_secs(5)).unwrap();
        });
    }

    #[test]
    fn a_test_never_reaches_the_keys_of_the_person() {
        let at = folder("folders-tools");
        let program = Program {
            file: at.join("maia.exe"),
            image: None,
            search: vec![],
        };
        let opening = Opening::new(program, Tools::stand_ins(&at), &at).unwrap();
        assert!(!opening.is_on() && opening.why_not().is_some());
        assert!(opening.set(true).is_err() && opening.set(false).is_err());
    }
}
