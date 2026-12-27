//! Mounts without GVFS, by programs that do it by themselves. Each is in a folder that is
//! called by its name, inside of one that is called by its address:
//! `…/maia/places/usb-mtp%3A%2F%2F1-2/Pixel 7`.

use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_base::files::read_start;
use maia_base::say;
use maia_base::tool::{Answer, Tool};
use maia_base::uri::{escape, unescape};

use super::Network;
use super::parts::Parts;
use super::usb::{self, Device};
use crate::network::address::{is_plugged, label};
use crate::network::{Failure, Kind, Login, Place};
use crate::sys::drives::octal;

/// A server far away or a phone with many files may take this long.
const PATIENCE: Duration = Duration::from_secs(60);

/// A program that mounts phones or cameras.
struct Mounter {
    name: &'static str,
    /// The arguments that choose the device, when the program can be told of it.
    args: fn(&Device) -> Option<Vec<String>>,
    /// Whether it goes on running where it was started.
    stays: bool,
    /// Whether it only counts devices, so that it is asked only when there is one to count.
    only_counts: bool,
}

impl Mounter {
    const fn new(name: &'static str, args: fn(&Device) -> Option<Vec<String>>) -> Self {
        Self {
            name,
            args,
            stays: false,
            only_counts: false,
        }
    }
}

/// The first that is there is taken.
const PHONES: [Mounter; 4] = [
    Mounter::new("jmtpfs", |device| {
        let (bus, number) = device.numbers?;
        Some(vec![format!("-device={bus},{number}")])
    }),
    Mounter {
        stays: true,
        ..Mounter::new("go-mtpfs", |device| {
            Some(vec!["-dev".into(), plain(&device.serial)?])
        })
    },
    Mounter::new("aft-mtp-mount", |device| {
        Some(vec!["-D".into(), plain(&device.serial)?])
    }),
    Mounter {
        only_counts: true,
        ..Mounter::new("simple-mtpfs", |_| {
            Some(vec!["--device".into(), "1".into()])
        })
    },
];
const CAMERAS: [Mounter; 1] = [Mounter::new("gphotofs", |device| {
    let (bus, number) = device.numbers?;
    Some(vec!["--port".into(), format!("usb:{bus:03},{number:03}")])
})];

impl Network {
    /// The points in the list of mounts that are in the folder of ours.
    fn own_mounts(&self) -> Vec<PathBuf> {
        let text = read_start(&self.mountinfo, 4 << 20).unwrap_or_default();
        let text = String::from_utf8_lossy(&text).into_owned();
        let points = text.lines().filter_map(|line| line.split(' ').nth(4));
        points
            .map(octal)
            .filter(|point| point.starts_with(&self.own))
            .collect()
    }

    /// What is mounted there.
    pub(super) fn own_places(&self) -> Vec<Place> {
        let place = |folder: PathBuf| {
            let mut parts = folder.strip_prefix(&self.own).ok()?.iter();
            let address = String::from_utf8(unescape(parts.next()?.to_str()?)).ok()?;
            Some(Place {
                name: parts.next()?.to_str()?.to_owned(),
                kind: Kind::of(&address)?,
                address,
                is_mounted: true,
                folder: Some(folder),
            })
        };
        self.own_mounts().into_iter().filter_map(place).collect()
    }

    /// Lets go of the folders of devices that were pulled out. Reading in them fails, and a
    /// device in the same port later would be taken for the one before.
    pub(super) fn tidy(&self, open: &[Place], plugged: &[Device]) {
        for place in open.iter().filter(|place| is_plugged(&place.address)) {
            let is_there = plugged
                .iter()
                .any(|device| device.address() == place.address);
            if let (false, Some(folder)) = (is_there, &place.folder) {
                let _ = self.fusermount(folder, true);
            }
        }
    }

    pub(super) fn unmount_own(&self, folder: &Path) -> Result<(), String> {
        self.fusermount(folder, false)
    }

    /// Unmounts `folder`, also while it is used if `is_gone`, and removes it.
    fn fusermount(&self, folder: &Path, is_gone: bool) -> Result<(), String> {
        let tool = self
            .tools
            .tool("fusermount3")
            .or_else(|_| self.tools.tool("fusermount"));
        let tool = tool
            .map_err(|_| "Closing this needs fusermount3")?
            .arg("-u");
        let tool = if is_gone { tool.arg("-z") } else { tool };
        let answer = tool.arg("--").arg(folder).timeout(PATIENCE).run();
        let answer = answer.map_err(|error| say::error(&error))?;
        if !answer.ok() {
            return Err(words(&answer));
        }
        self.remove(folder);
        Ok(())
    }

    /// Removes the empty folders of a mount. Whatever is in them stays.
    fn remove(&self, folder: &Path) {
        for folder in [Some(folder), folder.parent()].into_iter().flatten() {
            if folder.starts_with(&self.own) && folder != self.own {
                let _ = fs::remove_dir(folder);
            }
        }
    }

    /// An empty folder for `address`, which only this person can see into.
    fn folder_for(&self, address: &str, name: &str) -> io::Result<PathBuf> {
        let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        let name = name.replace(['/', '\\'], "_");
        let mut name = name.trim_matches(['.', ' ']);
        if name.is_empty() {
            name = "Device";
        }
        let folder = self.own.join(escape(address.as_bytes())).join(name);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)?;
        Ok(folder)
    }

    /// Has `mount` mount something at the folder for `address`, and waits until it is there.
    /// `mount` gives the program's answer, or nothing when it stays running.
    fn mount_own(
        &self,
        address: &str,
        name: &str,
        mount: impl FnOnce(&Path) -> io::Result<Option<Answer>>,
    ) -> Result<PathBuf, String> {
        let is_mounted = |folder: &PathBuf| self.own_mounts().contains(folder);
        let folder = self
            .folder_for(address, name)
            .map_err(|error| say::error(&error))?;
        if is_mounted(&folder) {
            return Ok(folder);
        }
        let until = Instant::now() + PATIENCE;
        let answer = mount(&folder).map_err(|error| say::error(&error));
        let failure = match answer {
            Ok(Some(answer)) if !answer.ok() => words(&answer),
            Err(words) => words,
            Ok(answer) => {
                // One that has ended has mounted, or never will.
                let until = answer.map_or(until, |_| Instant::now() + Duration::from_secs(5));
                while Instant::now() < until {
                    if is_mounted(&folder) {
                        return Ok(folder);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                "Nothing was mounted".into()
            }
        };
        self.remove(&folder);
        Err(failure)
    }

    /// Mounts a phone or a camera with the first program there is for it.
    pub(super) fn mount_device(&self, device: &Device) -> Result<PathBuf, Failure> {
        let programs: &[Mounter] = if device.is_camera { &CAMERAS } else { &PHONES };
        let phones = || {
            usb::plugged(&self.usb)
                .iter()
                .filter(|other| !other.is_camera)
                .count()
        };
        let mut refused = None;
        for program in programs {
            let Ok(tool) = self.tools.tool(program.name) else {
                continue;
            };
            if program.only_counts && phones() > 1 {
                continue;
            }
            let Some(args) = (program.args)(device) else {
                continue;
            };
            let mounted = self.mount_own(&device.address(), &device.name, |folder| {
                let tool = tool.args(args).arg(folder);
                if program.stays {
                    tool.launch().map(|()| None)
                } else {
                    tool.timeout(PATIENCE).run().map(Some)
                }
            });
            match mounted {
                Ok(folder) => return Ok(folder),
                Err(words) => refused = Some(words),
            }
        }
        Err(match refused {
            Some(words) => device.place().kind.hint(&words).into(),
            None if device.is_camera => "Opening cameras needs gvfs-gphoto2".into(),
            None => "Opening phones needs gvfs-mtp".into(),
        })
    }

    /// Mounts a share with sshfs or rclone.
    pub(super) fn mount_share(&self, address: &str, login: &Login) -> Result<PathBuf, Failure> {
        let parts = Parts::of(address).ok_or("This address can't be opened")?;
        if login.user.starts_with('-') || login.user.contains(char::is_control) {
            return Err(Failure::Login);
        }
        if parts.scheme == "sftp" {
            self.with_sshfs(address, &parts, login)
        } else {
            self.with_rclone(address, &parts, login)
        }
    }

    fn with_sshfs(&self, address: &str, parts: &Parts, login: &Login) -> Result<PathBuf, Failure> {
        let sshfs = self
            .tools
            .tool("sshfs")
            .map_err(|_| "Opening this needs gvfs or sshfs")?;
        let mounted = self.mount_own(address, &label(address), |folder| {
            let tool = sftp(sshfs, parts, login, folder);
            tool.timeout(PATIENCE).run().map(Some)
        });
        mounted.map_err(|words| refused(&words))
    }

    fn with_rclone(&self, address: &str, parts: &Parts, login: &Login) -> Result<PathBuf, Failure> {
        let remote = remote(parts, login).ok_or("Opening this needs gvfs")?;
        if !self.tools.have("rclone") {
            return Err("Opening this needs gvfs or rclone".into());
        }
        let password = self.obscured(login)?;
        let rclone = |args: &[&str]| {
            let tool = self.tools.tool("rclone")?.args(args);
            // Its own settings are not needed, and what is asked for here is not kept.
            let tool = tool.env("RCLONE_CONFIG", "/dev/null").timeout(PATIENCE);
            let settings = remote.settings.iter();
            let tool = settings.fold(tool, |tool, (name, value)| tool.env(name, value));
            let tool = match &password {
                Some(password) => tool.env(&format!("RCLONE_{}_PASS", remote.kind), password),
                None => tool,
            };
            io::Result::Ok(tool.arg("--").arg(&remote.path))
        };
        let mounted = self.mount_own(address, &label(address), |folder| {
            // It would mount what it cannot read, so that is tried before.
            let quick = ["--max-depth", "1", "--retries", "1", "--contimeout", "15s"];
            let look = rclone(&[&["lsf"], &quick[..]].concat())?.run()?;
            if !look.ok() {
                return Ok(Some(look));
            }
            let mount = rclone(&["mount", "--daemon", "--vfs-cache-mode", "writes"])?;
            mount.arg(folder).run().map(Some)
        });
        mounted.map_err(|words| refused(&words))
    }

    /// The password the way rclone reads it.
    fn obscured(&self, login: &Login) -> Result<Option<String>, Failure> {
        if login.password.is_empty() || login.is_anonymous {
            return Ok(None);
        }
        let tool = self
            .tools
            .tool("rclone")
            .map_err(|_| "Opening this needs rclone")?;
        let tool = tool.args(["obscure", "-"]).input(login.password.bytes());
        let answer = tool.run().map_err(|error| say::error(&error))?;
        if !answer.ok() {
            return Err(words(&answer).into());
        }
        Ok(Some(answer.text().trim().to_owned()))
    }
}

/// `serial` for programs that choose a device by it. One of them reads a pattern.
fn plain(serial: &str) -> Option<String> {
    let is_plain = serial.len() >= 4 && serial.bytes().all(|byte| byte.is_ascii_alphanumeric());
    is_plain.then(|| serial.to_owned())
}

/// What sshfs or rclone complained about, as something to do about it where that is known.
fn refused(words: &str) -> Failure {
    let signs = [
        "Permission denied",
        "nauthorized",
        "LOGON_FAILURE",
        "ogin incorrect",
        "530 ",
    ];
    if signs.iter().any(|sign| words.contains(sign)) {
        Failure::Login
    } else if words.contains("Host key verification failed") {
        "This server was never seen before. Connect to it once with ssh in a terminal".into()
    } else {
        words.into()
    }
}

/// The last line of a complaint, without the time that some begin with.
fn words(answer: &Answer) -> String {
    let line = answer
        .complaint
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty());
    let line = line.unwrap_or("It failed without saying why");
    let line = line.rsplit_once(" ERROR : ").map_or(line, |(_, line)| line);
    line.trim_end_matches('.').to_owned()
}

/// sshfs for the server and the folder in `parts`.
fn sftp(sshfs: Tool, parts: &Parts, login: &Login, folder: &Path) -> Tool {
    let user = if parts.user.is_empty() {
        &login.user
    } else {
        &parts.user
    };
    let at = if user.is_empty() {
        String::new()
    } else {
        format!("{user}@")
    };
    let path = if parts.path.is_empty() {
        String::new()
    } else {
        format!("/{}", parts.path)
    };
    // Nobody is there to answer in a terminal, so a server that is new is refused.
    let mut options = "reconnect,ServerAliveInterval=15,StrictHostKeyChecking=yes".to_owned();
    if let Some(port) = parts.port {
        options.push_str(",port=");
        options.push_str(&port.to_string());
    }
    options.push_str(if login.password.is_empty() {
        ",BatchMode=yes"
    } else {
        ",password_stdin"
    });
    let tool = sshfs
        .arg("-o")
        .arg(options)
        .arg(format!("{at}{}:{path}", parts.host))
        .arg(folder);
    if login.password.is_empty() {
        tool
    } else {
        let mut line = login.password.bytes().to_vec();
        line.push(b'\n');
        tool.input(line)
    }
}

/// A share as rclone names it, with what it reads from its environment.
struct Remote {
    kind: &'static str,
    path: String,
    settings: Vec<(String, String)>,
}

fn remote(parts: &Parts, login: &Login) -> Option<Remote> {
    let user = if parts.user.is_empty() {
        &login.user
    } else {
        &parts.user
    };
    let user = if login.is_anonymous { "" } else { user };
    let host = parts
        .host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = parts.port.map(|port| port.to_string());
    let (kind, mut settings) = match parts.scheme.as_str() {
        "smb" => ("SMB", vec![("HOST", host)]),
        "ftp" => ("FTP", vec![("HOST", host)]),
        "ftps" => ("FTP", vec![("HOST", host), ("EXPLICIT_TLS", "true".into())]),
        "ftpis" => ("FTP", vec![("HOST", host), ("TLS", "true".into())]),
        "dav" | "davs" => {
            let scheme = if parts.scheme == "dav" {
                "http"
            } else {
                "https"
            };
            let port = parts
                .port
                .map(|port| format!(":{port}"))
                .unwrap_or_default();
            (
                "WEBDAV",
                vec![("URL", format!("{scheme}://{}{port}", parts.host))],
            )
        }
        _ => return None,
    };
    if let (Some(port), "SMB" | "FTP") = (port, kind) {
        settings.push(("PORT", port));
    }
    if !user.is_empty() {
        settings.push(("USER", user.to_owned()));
    } else if kind != "WEBDAV" {
        // Otherwise it would be the name of this person here.
        settings.push((
            "USER",
            if kind == "FTP" { "anonymous" } else { "guest" }.into(),
        ));
    }
    let name = |(name, value)| (format!("RCLONE_{kind}_{name}"), value);
    Some(Remote {
        kind,
        path: format!(":{}:{}", kind.to_ascii_lowercase(), parts.path),
        settings: settings.into_iter().map(name).collect(),
    })
}
