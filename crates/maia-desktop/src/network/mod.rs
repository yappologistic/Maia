//! Shares of other computers, and phones and cameras on a cable, as folders.
//!
//! GVFS does this where it is installed: `gio` mounts an address, and a bridge shows it as an
//! ordinary folder. Where GVFS or the part of it that is needed is missing, a program that
//! mounts such a thing by itself is used: sshfs or rclone for servers, jmtpfs and the like for
//! phones, gphotofs for cameras. Those mounts are in a folder of Maia's own.

mod address;
mod gio;
mod own;
#[cfg(test)]
mod tests;
mod usb;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use maia_base::tool::Tools;
use maia_base::work::lock;

use crate::place::{Folders, Kernel};
use crate::secret::Secret;
pub use address::{is_address, label, typed};

/// What a [`Place`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder of another computer.
    Share,
    /// A phone, a tablet or a player.
    Phone,
    /// A camera, or a phone that gives only its pictures.
    Camera,
}

/// Something that opens as a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// What it calls itself, "Pixel 7".
    pub name: String,
    /// Its address, by which it is opened and closed. It stays the same while it is there.
    pub address: String,
    /// What it is.
    pub kind: Kind,
    /// Whether it is open.
    pub is_mounted: bool,
    /// The folder it is, once it is open. An open place without one cannot be shown.
    pub folder: Option<PathBuf>,
}

/// Who asks for a share.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Login {
    /// The name there; empty for the usual one.
    pub user: String,
    /// The password; empty when none was typed.
    pub password: Secret,
    /// Without a name.
    pub is_anonymous: bool,
}

/// Something only the person can decide while a share is opened, such as whether a server that
/// was never seen before is the right one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// What it is about, several lines at times.
    pub text: String,
    /// What can be answered.
    pub choices: Vec<String>,
}

/// Asks a [`Question`] and waits for the place of the answer; `None` gives up. It is called on
/// the thread that opens the share.
pub type Ask<'a> = &'a dyn Fn(&Question) -> Option<usize>;

/// A place that was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    /// The folder it is.
    pub folder: PathBuf,
    /// What to do when the folder is empty, though nothing failed: a locked phone says nothing
    /// else.
    pub advice: Option<&'static str>,
}

/// Why a place was not opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The name or the password is wrong or missing. Asking for them may help.
    Login,
    /// The person gave up at a question.
    Cancelled,
    /// Anything else, in words. A program that is missing is named in them.
    Other(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::Login => "Wrong user name or password",
            Self::Cancelled => "Cancelled",
            Self::Other(words) => words,
        })
    }
}

impl From<String> for Failure {
    fn from(words: String) -> Self {
        Self::Other(words)
    }
}

impl From<&str> for Failure {
    fn from(words: &str) -> Self {
        Self::Other(words.into())
    }
}

impl Kind {
    /// `words`, with what may help against them.
    fn hint(self, words: &str) -> String {
        match self {
            Self::Share => words.to_owned(),
            Self::Phone => format!("{words}. {PHONE_ADVICE}, and close other programs that use it"),
            Self::Camera => {
                format!("{words}. Turn the camera on, and close other programs that use it")
            }
        }
    }
}

/// What an empty or silent phone needs.
const PHONE_ADVICE: &str =
    "Unlock the phone and choose File transfer in the notice it shows about USB";

/// The network places and devices of this computer. Every method waits for other programs, so
/// none is for the thread that draws.
#[derive(Clone, Debug)]
pub struct Network {
    tools: Tools,
    /// Where the bridge of GVFS shows its folders.
    bridges: Vec<PathBuf>,
    /// Where data of programs is, for what GVFS can do.
    data: Vec<PathBuf>,
    /// The folder of the mounts of our own.
    own: PathBuf,
    /// `/sys/bus/usb/devices`.
    usb: PathBuf,
    /// `/proc/self/mountinfo`.
    mountinfo: PathBuf,
    /// The folders of what is mounted, which are asked for once. Only of what is listed.
    folders: Arc<Mutex<BTreeMap<String, PathBuf>>>,
}

impl Network {
    /// The places of this computer.
    pub fn new(tools: Tools, folders: &Folders, kernel: &Kernel) -> Self {
        let mut bridges = vec![folders.home.join(".gvfs")];
        bridges.extend(folders.runtime.iter().map(|runtime| runtime.join("gvfs")));
        let own = folders.runtime.as_ref().unwrap_or(&folders.state);
        let mut data = vec![folders.data.clone()];
        data.extend(folders.data_dirs.iter().cloned());
        Self {
            tools,
            bridges,
            data,
            own: own.join("maia/places"),
            usb: kernel.usb.clone(),
            mountinfo: kernel.mounts.clone(),
            folders: Arc::default(),
        }
    }

    /// The open shares, and every phone and camera that is plugged in, open or not.
    pub fn list(&self) -> Vec<Place> {
        let mut places = self.gio_places();
        let own = self.own_places();
        let mut known = lock(&self.folders);
        known.retain(|address, _| {
            places
                .iter()
                .any(|place| place.is_mounted && place.address == *address)
        });
        let known_now = known.clone();
        // Asking for more may take long.
        drop(known);
        for place in places.iter_mut().filter(|place| place.is_mounted) {
            let known = known_now.get(&place.address).cloned();
            place.folder = known.or_else(|| self.gio_folder(&place.address));
            if let Some(folder) = &place.folder {
                lock(&self.folders).insert(place.address.clone(), folder.clone());
            }
        }
        let plugged = usb::plugged(&self.usb);
        self.tidy(&own, &plugged);
        for device in usb::unlisted(&places, plugged) {
            let open = own.iter().find(|open| open.address == device.address());
            places.push(open.cloned().unwrap_or_else(|| device.place()));
        }
        places.extend(own.into_iter().filter(|place| place.kind == Kind::Share));
        places
    }

    /// Opens what is at `address`: that of a [`Place`], or one that was [`typed`].
    pub fn open(&self, address: &str, login: &Login, ask: Ask<'_>) -> Result<Opened, Failure> {
        let folder = if usb::is_address(address) {
            self.open_device(address, ask)?
        } else {
            self.open_address(address, login, ask)?
        };
        let is_phone = Kind::of(address) == Some(Kind::Phone);
        let is_empty =
            || std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_none());
        let advice = (is_phone && is_empty()).then_some(PHONE_ADVICE);
        Ok(Opened { folder, advice })
    }

    fn open_address(&self, address: &str, login: &Login, ask: Ask<'_>) -> Result<PathBuf, Failure> {
        let kind =
            Kind::of(address).ok_or_else(|| format!("{address} is no address of a share"))?;
        if !self.tools.have("gio") {
            return self.mount_share(address, login);
        }
        let refused = match self.gio_mount(address, login, ask) {
            Ok(()) => {
                if let Some(folder) = self.gio_folder(address) {
                    return Ok(folder);
                }
                // Nobody sees it, and it would keep a phone from being opened in another way.
                let _ = self.gio_unmount(address);
                Failure::from("Showing it as a folder needs gvfs-fuse")
            }
            Err(Failure::Other(words)) if self.gvfs_can(address) || !gio::is_unknown(&words) => {
                return Err(kind.hint(&words).into());
            }
            Err(Failure::Other(words)) => Failure::Other(match gio::part_for(address) {
                Some(part) => format!("Opening this needs {part}"),
                None => words,
            }),
            Err(failure) => return Err(failure),
        };
        if kind != Kind::Share {
            return Err(refused);
        }
        // What stands in the way of GVFS is more to the point than what stands in the way of
        // the others.
        self.mount_share(address, login)
            .map_err(|failure| match failure {
                Failure::Other(_) => refused,
                failure => failure,
            })
    }

    /// Opens a device that GVFS does not list.
    fn open_device(&self, address: &str, ask: Ask<'_>) -> Result<PathBuf, Failure> {
        let device = usb::plugged(&self.usb).into_iter();
        let device = device
            .filter(|device| device.address() == address)
            .find(|_| true);
        let device = device.ok_or("It is no longer plugged in")?;
        // The part of GVFS may be there though the one that lists devices is not, or though
        // the system's rules for such devices do not know this one.
        let direct = device.gvfs_address();
        let refused = if self.tools.have("gio") && self.gvfs_can(&direct) {
            match self.open_address(&direct, &Login::default(), ask) {
                Ok(folder) => return Ok(folder),
                Err(refused) => Some(refused),
            }
        } else {
            None
        };
        self.mount_device(&device)
            .map_err(|missing| refused.unwrap_or(missing))
    }

    /// Closes a place that [`Network::list`] gave.
    pub fn close(&self, place: &Place) -> Result<(), String> {
        match &place.folder {
            Some(folder) if folder.starts_with(&self.own) => self.unmount_own(folder),
            _ => self.gio_unmount(&place.address),
        }
    }
}
