use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use maia_base::files::{self, read_start, write_whole};
use maia_base::tool::{Tool, Tools};
use serde::{Deserialize, Serialize};

use super::{INTERFACE, NAME};
use crate::place::{Folders, Session};
use crate::sys::linux::dbus::{Bus, service};
use crate::sys::linux::keyfile;

const GROUP: &str = "preferred";
const PORTAL_FILE: &str = "[portal]\nDBusName=org.freedesktop.impl.portal.desktop.maia\n\
                           Interfaces=org.freedesktop.impl.portal.FileChooser;\n";
/// These files are a few lines.
const LONGEST: u64 = 1 << 20;

/// A version of xdg-desktop-portal.
pub(crate) type Version = (u32, u32, u32);
/// From here on it asks the first backend of a list that is there. Older ones take the names in a
/// list as equals, so there the desktop's own could come before Maia.
const IN_ORDER: Version = (1, 19, 0);
/// From here on it reads every `portals.conf` it finds, and not just the first.
const MERGES: Version = (1, 21, 1);

/// What turning it on found, to put back when it is turned off.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
struct Before {
    /// The `portals.conf` the line went into.
    file: PathBuf,
    /// Its text when Maia made it; `None` when it was there before.
    made: Option<String>,
    /// The value the line had before; `None` when there was no such line.
    value: Option<String>,
}

/// Which backend the portal asks for files: turning Maia's on and off for this person.
///
/// Everything here reads and writes files or asks the bus, so it is for a worker.
#[derive(Clone, Debug)]
pub(crate) struct Routing {
    folders: Folders,
    /// In lower case, most specific first.
    desktops: Vec<String>,
    /// Folders below the person's own that may hold a `portals.conf`, most important first.
    system: Vec<PathBuf>,
    /// Where the installed portal's programs may be.
    programs: Vec<PathBuf>,
    /// Where the previous routing is remembered.
    memory: PathBuf,
    bus: Option<String>,
    tools: Tools,
}

impl Routing {
    /// That of this person and session. `memory` is a file of Maia's own that remembers how it
    /// was before.
    pub(crate) fn new(
        folders: &Folders,
        session: &Session,
        tools: &Tools,
        memory: PathBuf,
    ) -> Self {
        let below = |folder: &PathBuf| folder.join("xdg-desktop-portal");
        let system = folders.config_dirs.iter().map(below);
        let system = system
            .chain(["/etc/xdg-desktop-portal".into()])
            .chain(folders.all_data().map(below));
        Self {
            system: system.collect(),
            programs: [
                "/usr/libexec",
                "/usr/lib/xdg-desktop-portal",
                "/usr/lib",
                "/run/current-system/sw/libexec",
            ]
            .map(PathBuf::from)
            .into(),
            desktops: session
                .desktops
                .iter()
                .map(|name| name.to_lowercase())
                .collect(),
            folders: folders.clone(),
            memory,
            bus: session.bus.clone(),
            tools: tools.clone(),
        }
    }

    /// The same looking for files of the system only below `system`.
    #[cfg(test)]
    pub(super) fn within(mut self, system: Vec<PathBuf>, programs: PathBuf) -> Self {
        self.system = system;
        self.programs = vec![programs];
        self
    }

    pub(super) fn portal_file(&self) -> PathBuf {
        let portals = self.folders.data.join("xdg-desktop-portal/portals");
        portals.join("maia.portal")
    }

    /// The `portals.conf` in `folder` that is read for this desktop, when there is one.
    fn conf_in(&self, folder: &Path) -> Option<PathBuf> {
        let own = self.desktops.iter();
        let own = own.map(|name| folder.join(format!("{name}-portals.conf")));
        own.chain([folder.join("portals.conf")])
            .find(|path| path.is_file())
    }

    /// The person's `portals.conf` for the line: the one read now, or a new one.
    fn own_conf(&self) -> PathBuf {
        let folder = self.folders.config.join("xdg-desktop-portal");
        self.conf_in(&folder).unwrap_or_else(|| {
            let first = self.desktops.first();
            let name = first.map(|name| format!("{name}-portals.conf"));
            folder.join(name.unwrap_or_else(|| "portals.conf".into()))
        })
    }

    fn before(&self) -> Option<Before> {
        serde_json::from_slice(&read_start(&self.memory, LONGEST)?).ok()
    }

    /// Writes the portal's file, the one for the bus and the line in `portals.conf`, for a portal
    /// of this `version`.
    pub(crate) fn turn_on(&self, maia: &Path, version: Option<Version>) -> io::Result<()> {
        self.put_service(maia)?;
        let before = self.before();
        let known = before.as_ref().map(|before| before.file.clone());
        let file = known.filter(|file| file.is_file());
        let file = file.unwrap_or_else(|| self.own_conf());
        let there = text(&file)?;
        // A new file holds only this line where the portal looks further for the rest. Where it
        // reads the first file alone, it starts as a copy of the one read now: the line by
        // itself would drop the desktop's choices for screen sharing and screenshots.
        let made = match &there {
            Some(_) => None,
            None if version >= Some(MERGES) => Some(String::new()),
            None => {
                let mut system = self.system.iter();
                let now = system.find_map(|folder| self.conf_in(folder));
                Some(
                    now.map(|now| text(&now))
                        .transpose()?
                        .flatten()
                        .unwrap_or_default(),
                )
            }
        };
        let old = there.or_else(|| made.clone()).unwrap_or_default();
        let now = keyfile::get(&old, GROUP, INTERFACE).and_then(besides_maia);
        let before = before.filter(|before| before.file == file && names_maia(&old));
        let value = if let Some(before) = before {
            now.or(before.value)
        } else {
            let before = Before {
                file: file.clone(),
                made,
                value: now,
            };
            files::save_json(&self.memory, &before)?;
            before.value
        };
        let is_ordered = version >= Some(IN_ORDER);
        put(&file, &with_maia(&old, value.as_deref(), is_ordered))
    }

    /// Has the bus start `maia` for the portal. The portal's file goes with that for the bus, or
    /// the portal would go on asking a Maia that is no longer there. True when something changed.
    fn put_service(&self, maia: &Path) -> io::Result<bool> {
        let file = self.portal_file();
        let changed = service::put(&self.folders, NAME, maia, "--portal", Some(&file))?;
        // Last, as `refresh` takes it for a sign that the portal was told all of this.
        put(&file, PORTAL_FILE)?;
        Ok(changed)
    }

    /// Puts the routing back as it was and takes Maia's files away.
    pub(super) fn turn_off(&self) -> io::Result<()> {
        if let Some(before) = self.before() {
            let now = text(&before.file)?;
            // Where it names another by now, somebody chose that since.
            if let Some(now) = now.filter(|now| names_maia(now)) {
                let value = before.value.as_deref();
                let is_made = before.made.is_some_and(|made| {
                    [false, true]
                        .map(|is_ordered| with_maia(&made, value, is_ordered))
                        .contains(&now)
                });
                if is_made {
                    // Nobody changed it since: it goes as it came.
                    fs::remove_file(&before.file)?;
                } else {
                    let behind = keyfile::get(&now, GROUP, INTERFACE).and_then(besides_maia);
                    let value = behind.as_deref().or(value);
                    put(&before.file, &keyfile::set(&now, GROUP, INTERFACE, value))?;
                }
            }
            fs::remove_file(&self.memory)?;
        }
        if text(&self.portal_file())?.is_some_and(|text| text.contains("maia")) {
            fs::remove_file(self.portal_file())?;
        }
        service::remove(&self.folders, NAME)?;
        Ok(())
    }

    /// Whether the portal is told to ask Maia.
    pub(crate) fn is_on(&self) -> bool {
        let file = self.before().map(|before| before.file);
        let file = file.unwrap_or_else(|| self.own_conf());
        let text = text(&file).ok().flatten().unwrap_or_default();
        names_maia(&text)
    }

    /// Whether there is anything of the backend's to take away.
    pub(crate) fn has_traces(&self) -> bool {
        self.is_on() || self.portal_file().exists() || service::path(&self.folders, NAME).exists()
    }

    /// What keeps it from working here, in words for the row that turns it on.
    pub(crate) fn missing(&self) -> Option<&'static str> {
        let portals = |folder: &PathBuf| folder.join("xdg-desktop-portal/portals/maia.portal");
        let packaged = self
            .folders
            .data_dirs
            .iter()
            .any(|data| portals(data).is_file());
        missing(self.version(), packaged)
    }

    /// The installed portal's version, asked of the program itself.
    fn version(&self) -> Option<Version> {
        let mut places = self.programs.iter();
        let program = places.find_map(|folder| {
            let program = folder.join("xdg-desktop-portal");
            Tool::program(&program).ok()
        })?;
        let answer = program.arg("--version").most_output(4 << 10).run().ok()?;
        version_in(&answer.text())
    }

    /// Turns it on, with `maia` as the program, or off, and has the bus and the portal read
    /// their files again. Says what is so now, or what is still in the way.
    pub(crate) fn set(&self, on: Option<&Path>) -> io::Result<&'static str> {
        match on {
            Some(maia) => {
                self.turn_on(maia, self.version())?;
            }
            None => self.turn_off()?,
        }
        let restarted = self.restart();
        Ok(match (on.is_some(), restarted) {
            (true, _) if let Some(missing) = self.missing() => missing,
            (true, true) => "Apps that use the portal now open and save files with Maia",
            (false, true) => "Apps open and save files with the desktop's dialog again",
            (true, false) => {
                "Apps open and save files with Maia after the next login, \
                 or once xdg-desktop-portal restarts"
            }
            (false, false) => {
                "Apps go back to the desktop's dialog after the next login, \
                 or once xdg-desktop-portal restarts"
            }
        })
    }

    /// Has a running portal start again to read its files, which it does only at its start.
    /// False when one runs that is not systemd's to restart.
    fn restart(&self) -> bool {
        const UNIT: &str = "xdg-desktop-portal.service";
        let Some(Ok(mut bus)) = self.bus.as_deref().map(Bus::connect) else {
            return true;
        };
        // One that refuses reads its files at the next login.
        let _ = bus.reload();
        if !bus.has_owner("org.freedesktop.portal.Desktop") {
            // The next application to ask starts one, which reads the new files.
            return true;
        }
        let systemctl = |arguments: &[&str]| {
            let tool = self.tools.tool("systemctl");
            let answer = tool.and_then(|tool| tool.arg("--user").args(arguments).run());
            answer.is_ok_and(|answer| answer.ok())
        };
        systemctl(&["--quiet", "is-active", UNIT]) && systemctl(&["restart", UNIT])
    }

    /// Names the backend that was asked before behind Maia, where Maia 0.8.0 or an older portal
    /// left the line without it.
    fn name_the_one_before(&self) -> io::Result<()> {
        let Some(before) = self.before() else {
            return Ok(());
        };
        let now = text(&before.file)?.unwrap_or_default();
        let is_alone = keyfile::get(&now, GROUP, INTERFACE) == Some("maia");
        let new = with_maia(&now, before.value.as_deref(), true);
        // The portal is a program to start, so it is asked only where that matters.
        if is_alone && new != now && self.version() >= Some(IN_ORDER) {
            put(&before.file, &new)?;
        }
        Ok(())
    }

    /// At start: a service file that names another copy of Maia (one that was moved, or
    /// installed since) names `maia` again. Files that went while Maia was not there come back.
    pub(crate) fn refresh(&self, maia: &Path) {
        let ours = self.before().is_some() || service::path(&self.folders, NAME).is_file();
        if !ours || !self.is_on() {
            return;
        }
        // It works without this as long as Maia is there.
        let _ = self.name_the_one_before();
        let was_known = self.portal_file().is_file();
        match self.put_service(maia) {
            // The portal has started without Maia since. One that cannot be restarted here learns
            // of it at the next login.
            Ok(_) if !was_known => _ = self.restart(),
            Ok(true) => service::reload(self.bus.as_deref()),
            _ => {}
        }
    }
}

/// Whether a `portals.conf` with this text has the portal ask Maia first.
fn names_maia(text: &str) -> bool {
    let value = keyfile::get(text, GROUP, INTERFACE).unwrap_or_default();
    value.split(';').next().map(str::trim) == Some("maia")
}

/// What a line names besides Maia in the first place. `None` when that is nothing.
fn besides_maia(value: &str) -> Option<String> {
    let (first, rest) = value.split_once(';').unwrap_or((value, ""));
    let rest = if first.trim() == "maia" { rest } else { value };
    (!keyfile::list(rest).is_empty()).then(|| rest.to_owned())
}

/// A `portals.conf` with this text that has the portal ask Maia first, and what the line named
/// before, `value`, when Maia is gone and the portal takes a list in order.
fn with_maia(text: &str, value: Option<&str>, is_ordered: bool) -> String {
    // "none" anywhere in the list turns all of it off.
    let is_none = |value: &str| keyfile::list(value).iter().any(|name| name == "none");
    let line = match value {
        Some(value) if is_ordered && !is_none(value) => format!("maia;{value}"),
        _ => "maia".into(),
    };
    keyfile::set(text, GROUP, INTERFACE, Some(&line))
}

/// The text of a file; `None` when there is none. One that cannot be read whole is an error, so
/// nothing is written over it.
fn text(path: &Path) -> io::Result<Option<String>> {
    match read_start(path, LONGEST) {
        Some(bytes) => match String::from_utf8(bytes) {
            Ok(text) if (text.len() as u64) < LONGEST => Ok(Some(text)),
            _ => Err(io::ErrorKind::InvalidData.into()),
        },
        None if path.exists() => Err(io::ErrorKind::PermissionDenied.into()),
        None => Ok(None),
    }
}

/// Writes `new` unless it is there already. A link stays one.
fn put(path: &Path, new: &str) -> io::Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    if text(&path)?.as_deref() == Some(new) {
        return Ok(());
    }
    write_whole(&path, new.as_bytes())
}

/// The numbers of "xdg-desktop-portal 1.18.4".
pub(super) fn version_in(text: &str) -> Option<Version> {
    let mut parts = text.split_whitespace().last()?.split('.');
    let mut next = || parts.next().and_then(|part| part.parse().ok());
    Some((next()?, next().unwrap_or(0), next().unwrap_or(0)))
}

/// Before 1.20.1 the portal reads backends only where packages put them.
pub(super) fn missing(version: Option<Version>, packaged: bool) -> Option<&'static str> {
    match version {
        None => Some("Needs xdg-desktop-portal, which isn't installed."),
        Some(version) if version < (1, 20, 1) && !packaged => {
            Some("This xdg-desktop-portal only reads /usr/share: install Maia's package.")
        }
        Some(_) => None,
    }
}
