//! Where a person's files are, and what kind of session this is. Read once from the
//! environment at start; everything else in the crate gets it handed in.

use std::env;
use std::path::{Path, PathBuf};

use maia_base::paths;

use crate::dbus;

/// The folders of the desktop's specifications for one person.
#[derive(Clone, Debug)]
pub struct Folders {
    /// The home folder.
    pub home: PathBuf,
    /// Their settings (`~/.config`).
    pub config: PathBuf,
    /// The system's settings, most important first (`/etc/xdg`).
    pub config_dirs: Vec<PathBuf>,
    /// Their data (`~/.local/share`).
    pub data: PathBuf,
    /// The system's data, most important first (`/usr/local/share`, `/usr/share`).
    pub data_dirs: Vec<PathBuf>,
    /// What programs remember (`~/.local/state`).
    pub state: PathBuf,
    /// Programs of their own (`~/.local/bin`).
    pub bin: PathBuf,
    /// Sockets and mounts of this login; a system without a login manager has none.
    pub runtime: Option<PathBuf>,
}

impl Folders {
    /// Those of whoever runs Maia.
    pub fn user() -> Self {
        Self {
            home: paths::home(),
            config: paths::config_home(),
            config_dirs: paths::config_dirs(),
            data: paths::data_home(),
            data_dirs: paths::data_dirs(),
            state: paths::state_home(),
            bin: paths::bin_home(),
            runtime: paths::runtime_dir(),
        }
    }

    /// A home of a test's own at `root`, with a system beside it.
    #[cfg(test)]
    pub(crate) fn below(root: &Path) -> Self {
        Self {
            home: root.join("home"),
            config: root.join("home/.config"),
            config_dirs: vec![root.join("etc/xdg")],
            data: root.join("home/.local/share"),
            data_dirs: vec![root.join("usr/share")],
            state: root.join("home/.local/state"),
            bin: root.join("home/.local/bin"),
            runtime: Some(root.join("run")),
        }
    }

    /// Every data folder, the person's own first.
    pub(crate) fn all_data(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.data).chain(&self.data_dirs)
    }

    /// Every settings folder, the person's own first.
    pub(crate) fn all_config(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.config).chain(&self.config_dirs)
    }
}

/// What windows are shown with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    /// A Wayland compositor (X11 programs may work too).
    Wayland,
    /// An X server.
    X11,
    /// Nothing: a console or a remote shell.
    None,
}

/// Where the kernel tells of devices and of what is mounted.
#[derive(Clone, Debug)]
pub struct Kernel {
    /// The table of mounts.
    pub mounts: PathBuf,
    /// A folder for each disk.
    pub disks: PathBuf,
    /// A folder for each device on USB.
    pub usb: PathBuf,
}

impl Kernel {
    /// The one that runs.
    pub fn system() -> Self {
        Self {
            mounts: "/proc/self/mountinfo".into(),
            disks: "/sys/block".into(),
            usb: "/sys/bus/usb/devices".into(),
        }
    }

    /// What `folder` has in the files `mountinfo`, `block` and `usb`, for tests and pictures.
    pub fn stand_in(folder: &Path) -> Self {
        Self {
            mounts: folder.join("mountinfo"),
            disks: folder.join("block"),
            usb: folder.join("usb"),
        }
    }
}

/// The session Maia runs in.
#[derive(Clone, Debug)]
pub struct Session {
    /// The desktop and what it is like, most specific first (`$XDG_CURRENT_DESKTOP`).
    pub desktops: Vec<String>,
    /// What windows are shown with.
    pub display: Display,
    /// The name of the display, for telling two sessions of one person apart.
    pub display_name: String,
    /// The address of the session bus, when there is one.
    pub bus: Option<String>,
    /// The address of the system's bus.
    pub system_bus: String,
    /// The terminal the person prefers (`$TERMINAL`), a name or a path, perhaps with options.
    pub terminal: Option<String>,
    /// The language and what it falls back to, as in names of `.desktop` keys: `de_AT`, `de`.
    pub languages: Vec<String>,
}

impl Session {
    /// The one Maia was started in.
    pub fn current() -> Self {
        let get = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
        let (wayland, x11) = (get("WAYLAND_DISPLAY"), get("DISPLAY"));
        let locale = get("LC_ALL")
            .or_else(|| get("LC_MESSAGES"))
            .or_else(|| get("LANG"));
        Self {
            desktops: get("XDG_CURRENT_DESKTOP")
                .or_else(|| get("XDG_SESSION_DESKTOP"))
                .map_or_default(|names| list(&names)),
            display: match (&wayland, &x11) {
                (Some(_), _) => Display::Wayland,
                (None, Some(_)) => Display::X11,
                (None, None) => Display::None,
            },
            display_name: wayland.or(x11).unwrap_or_default(),
            bus: dbus::session_address(
                get("DBUS_SESSION_BUS_ADDRESS").as_deref(),
                paths::runtime_dir().as_deref(),
            ),
            system_bus: dbus::system_address(get("DBUS_SYSTEM_BUS_ADDRESS").as_deref()),
            terminal: get("TERMINAL"),
            languages: languages(&locale.unwrap_or_default()),
        }
    }

    /// Whether the desktop calls itself `name`, in any case.
    pub fn is(&self, name: &str) -> bool {
        self.desktops
            .iter()
            .any(|desktop| desktop.eq_ignore_ascii_case(name))
    }

    /// A session with nothing in it.
    #[cfg(test)]
    pub(crate) fn bare() -> Self {
        Self {
            desktops: Vec::new(),
            display: Display::Wayland,
            display_name: "wayland-0".into(),
            bus: None,
            system_bus: String::new(),
            terminal: None,
            languages: Vec::new(),
        }
    }
}

fn list(names: &str) -> Vec<String> {
    let names = names.split(':').filter(|name| !name.is_empty());
    names.map(str::to_owned).collect()
}

/// The keys a locale (`sr_RS.UTF-8@latin`) goes through, in the order of the desktop entry
/// specification.
fn languages(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((rest, modifier)) => (rest, Some(modifier)),
        None => (locale, None),
    };
    let rest = rest.split('.').next().unwrap_or_default();
    let (language, country) = match rest.split_once('_') {
        Some((language, country)) => (language, Some(country)),
        None => (rest, None),
    };
    if matches!(language, "" | "C" | "POSIX") {
        return Vec::new();
    }
    let mut keys = Vec::new();
    if let (Some(country), Some(modifier)) = (country, modifier) {
        keys.push(format!("{language}_{country}@{modifier}"));
    }
    if let Some(country) = country {
        keys.push(format!("{language}_{country}"));
    }
    if let Some(modifier) = modifier {
        keys.push(format!("{language}@{modifier}"));
    }
    keys.push(language.to_owned());
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_falls_back_in_the_specified_order() {
        assert_eq!(
            languages("sr_RS.UTF-8@latin"),
            ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]
        );
        assert_eq!(languages("de_AT.UTF-8"), ["de_AT", "de"]);
        assert!(languages("C.UTF-8").is_empty() && languages("").is_empty());
        assert_eq!(list("ubuntu:GNOME"), ["ubuntu", "GNOME"]);
    }
}
