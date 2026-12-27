//! Where a person's files are, and what kind of session this is. Read once from the
//! environment at start; everything else in the crate gets it handed in.

use std::path::{Path, PathBuf};

use maia_base::mounts::{self, Mount};
use maia_base::paths;

use crate::sys;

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
}

/// What windows are shown with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    /// A Wayland compositor (X11 programs may work too).
    Wayland,
    /// An X server.
    X11,
    /// The one way of a system that has only one.
    System,
    /// Nothing: a console or a remote shell.
    None,
}

/// Where the kernel tells of devices and of what is mounted.
#[derive(Clone, Debug, PartialEq, Eq)]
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

    /// What is mounted, as it says now. This asks no disk.
    pub fn mounted(&self) -> Vec<Mount> {
        if *self == Self::system() {
            mounts::all()
        } else {
            mounts::written(&self.mounts)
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
        sys::session::current()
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
