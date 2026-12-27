//! GVFS, through `gio`: listing, mounting with its questions, and the folders.

use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use maia_base::say;
use maia_base::uri::unescape;
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::Network;
use crate::network::{Ask, Failure, Kind, Login, Place, Question};

/// How long a server may take, not counting the time a person thinks.
const PATIENCE: Duration = Duration::from_secs(90);
/// The most that is read of what `gio mount` says.
const MOST_SAID: usize = 64 << 10;

/// What GVFS needs to open `address`, by the name of its package.
pub(super) fn part_for(address: &str) -> Option<&'static str> {
    match address.split_once("://")?.0 {
        "mtp" => Some("gvfs-mtp"),
        "gphoto2" => Some("gvfs-gphoto2"),
        "smb" => Some("gvfs-smb"),
        _ => None,
    }
}

/// Whether `gio` says with these words that it knows nothing that opens such an address.
pub(super) fn is_unknown(words: &str) -> bool {
    let words = words.to_lowercase();
    ["implement mount", "not supported", "not mountable"]
        .iter()
        .any(|sign| words.contains(sign))
}

impl Network {
    /// Whether the part of GVFS that opens `address` is installed.
    pub(super) fn gvfs_can(&self, address: &str) -> bool {
        let scheme = address.split_once("://").map_or("", |(scheme, _)| scheme);
        let name = match scheme {
            "davs" => "dav",
            "ssh" => "sftp",
            scheme => scheme,
        };
        let file = format!("gvfs/mounts/{name}.mount");
        self.data.iter().any(|data| data.join(&file).exists())
    }

    /// Runs `gio` for a short answer.
    fn gio(&self, args: &[&str]) -> Result<String, String> {
        let tool = self.tools.tool("gio").map_err(|_| "This needs gio")?;
        let tool = tool.args(args).env("LC_ALL", "C.UTF-8");
        let answer = tool.timeout(Duration::from_secs(10)).run();
        let answer = answer.map_err(|error| say::error(&error))?;
        if answer.ok() {
            Ok(answer.text())
        } else {
            Err(reason(&answer.complaint))
        }
    }

    pub(super) fn gio_places(&self) -> Vec<Place> {
        let text = self.gio(&["mount", "-l", "-i"]);
        text.map(|text| places(&text)).unwrap_or_default()
    }

    /// The folder that the bridge shows for a mounted address.
    pub(super) fn gio_folder(&self, address: &str) -> Option<PathBuf> {
        let info = self
            .gio(&["info", "-a", "standard::name", address])
            .unwrap_or_default();
        let folder = info
            .lines()
            .find_map(|line| line.strip_prefix("local path: "));
        folder.map(PathBuf::from).or_else(|| self.bridged(address))
    }

    /// The same found by its name, for a device that is too busy or too locked to be asked:
    /// `mtp:host=Google_Pixel_7_2A09`.
    fn bridged(&self, address: &str) -> Option<PathBuf> {
        let (scheme, host) = address.split_once("://")?;
        Kind::of(address).filter(|kind| *kind != Kind::Share)?;
        let host = unescape(host.trim_end_matches('/'));
        let start = format!("{scheme}:host=");
        let entries = self
            .bridges
            .iter()
            .filter_map(|bridge| std::fs::read_dir(bridge).ok());
        let mut names = entries
            .flatten()
            .flatten()
            .map(|entry| (entry.file_name(), entry.path()));
        names.find_map(|(name, path)| {
            let name = name.to_str()?.strip_prefix(&start)?;
            // GVFS writes the brackets and commas of its numbers with signs of its own.
            (unescape(name) == host).then_some(path)
        })
    }

    pub(super) fn gio_unmount(&self, address: &str) -> Result<(), String> {
        if Kind::of(address).is_none() {
            return Err(format!("{address} is no address of a share"));
        }
        self.gio(&["mount", "-u", address]).map(drop)
    }

    /// Mounts `address`, answering what `gio` asks as it asks.
    pub(super) fn gio_mount(
        &self,
        address: &str,
        login: &Login,
        ask: Ask<'_>,
    ) -> Result<(), Failure> {
        let tool = self.tools.tool("gio").map_err(|_| "This needs gio")?;
        let anonymous = login.is_anonymous.then_some("-a");
        let tool = tool
            .arg("mount")
            .args(anonymous)
            .arg(address)
            .env("LC_ALL", "C.UTF-8");
        let started = tool.start(Stdio::piped(), Stdio::piped(), Stdio::piped());
        let mut running = started.map_err(|error| say::error(&error))?;
        let mut talk = Talk {
            input: running.child.stdin.take(),
            login,
            ask,
            asked_password: false,
            until: Instant::now() + PATIENCE,
            unanswered: String::new(),
        };
        let streams = (running.child.stdout.take(), running.child.stderr.take());
        let (Some(mut out), Some(mut err)) = streams else {
            return Err("gio cannot be talked to".into());
        };
        let complaint = talk.hear(&mut out, &mut err)?;
        // Nothing more is said to it.
        drop(talk);
        let status = running.child.wait().map_err(|error| say::error(&error))?;
        if status.success() || complaint.contains("already mounted") {
            Ok(())
        } else if complaint.contains("Login dialog cancelled") {
            // The answer that was chosen was to leave it.
            Err(Failure::Cancelled)
        } else {
            Err(reason(&complaint).into())
        }
    }
}

/// Adds what there is to `text`; false at the end.
fn read(stream: &mut impl Read, text: &mut String) -> bool {
    let mut chunk = [0; 4096];
    match stream.read(&mut chunk) {
        Ok(0) => false,
        Ok(count) => {
            // Letters cut in two are only in what people read, never in a prompt.
            text.push_str(&String::from_utf8_lossy(
                chunk.get(..count).unwrap_or_default(),
            ));
            true
        }
        Err(error) => error.kind() == ErrorKind::Interrupted,
    }
}

/// The answers to what `gio mount` asks.
struct Talk<'a> {
    input: Option<std::process::ChildStdin>,
    login: &'a Login,
    ask: Ask<'a>,
    asked_password: bool,
    until: Instant,
    /// What it said since the last answer.
    unanswered: String,
}

impl Talk<'_> {
    /// Listens until both streams end, and answers what is asked on `out`. Gives what was said on
    /// `err`.
    fn hear(
        &mut self,
        out: &mut (impl Read + AsFd),
        err: &mut (impl Read + AsFd),
    ) -> Result<String, Failure> {
        let mut complaint = String::new();
        let (mut is_out_open, mut is_err_open) = (true, true);
        while is_out_open || is_err_open {
            let left = self.until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("The server didn't answer".into());
            }
            let timeout = Timespec::try_from(left).ok();
            let mut waiting = Vec::with_capacity(2);
            if is_out_open {
                waiting.push(PollFd::new(out, PollFlags::IN));
            }
            if is_err_open {
                waiting.push(PollFd::new(err, PollFlags::IN));
            }
            let ready: Vec<bool> = match poll(&mut waiting, timeout.as_ref()) {
                Ok(_) => waiting
                    .iter()
                    .map(|stream| !stream.revents().is_empty())
                    .collect(),
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(say::error(&std::io::Error::from(error)).into()),
            };
            let mut ready = ready.into_iter();
            if is_out_open && ready.next() == Some(true) {
                is_out_open = read(out, &mut self.unanswered);
                self.answer()?;
            }
            if is_err_open && ready.next() == Some(true) {
                is_err_open = read(err, &mut complaint);
            }
            if self.unanswered.len() + complaint.len() > MOST_SAID {
                return Err("gio says too much".into());
            }
        }
        Ok(complaint)
    }

    /// Answers when what it said ends with a question.
    fn answer(&mut self) -> Result<(), Failure> {
        let said = self.unanswered.trim_end_matches(' ');
        let line = said
            .rsplit('\n')
            .next()
            .unwrap_or(said)
            .to_ascii_lowercase();
        if !line.ends_with(':') {
            return Ok(());
        }
        let is = |word| line.starts_with(word);
        if is("password") {
            if std::mem::replace(&mut self.asked_password, true) {
                // Asked again: this one was refused.
                return Err(Failure::Login);
            }
            self.say(self.login.password.bytes())
        } else if is("user") {
            self.say(self.login.user.as_bytes())
        } else if is("domain") {
            self.say(b"")
        } else if is("choice") {
            let question = question(said);
            let begun = Instant::now();
            let answer = (self.ask)(&question).filter(|at| *at < question.choices.len());
            self.until += begun.elapsed();
            let answer = answer.ok_or(Failure::Cancelled)? + 1;
            self.say(answer.to_string().as_bytes())
        } else {
            Ok(())
        }
    }

    fn say(&mut self, answer: &[u8]) -> Result<(), Failure> {
        self.unanswered.clear();
        // A line of its own would be the answer to the next question.
        if answer.contains(&b'\n') {
            return Err(Failure::Login);
        }
        if let Some(input) = &mut self.input {
            // If it is gone, its complaint says why.
            let _ = input
                .write_all(answer)
                .and_then(|()| input.write_all(b"\n"));
        }
        Ok(())
    }
}

/// The question in "Text\n[1] Yes\n[2] No\nChoice:".
fn question(said: &str) -> Question {
    let mut question = Question {
        text: String::new(),
        choices: Vec::new(),
    };
    for line in said.lines() {
        let choice = line
            .strip_prefix('[')
            .and_then(|line| line.split_once("] "));
        match choice {
            Some((number, choice)) if number.parse::<u8>().is_ok() => {
                question.choices.push(choice.to_owned());
            }
            _ if question.choices.is_empty() => {
                question.text.push_str(line.trim_end());
                question.text.push('\n');
            }
            _ => {}
        }
    }
    question.text = question.text.trim().to_owned();
    question
}

/// The end of what `gio` complains, which is the reason:
/// "gio: <smb://nas/x/>: Failed to mount Windows share: No such file or directory".
pub(super) fn reason(complaint: &str) -> String {
    let line = complaint
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty());
    let line = line.unwrap_or("It failed without saying why");
    let line = line
        .rsplit(": ")
        .next()
        .unwrap_or(line)
        .trim()
        .trim_end_matches('.');
    if line == "No such file or directory" {
        return "No server or share by that name".into();
    }
    let mut letters = line.chars();
    let first = letters
        .next()
        .map(|first| first.to_uppercase().collect::<String>());
    first.unwrap_or_default() + letters.as_str()
}

/// The shares and devices in what `gio mount -l -i` prints. Disks are not among them.
pub(super) fn places(text: &str) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    let mut add = |name: &str, address: &str, is_mounted| {
        let known = places.iter_mut().find(|place| place.address == address);
        if let Some(known) = known {
            known.is_mounted |= is_mounted;
        } else if let Some(kind) = Kind::of(address) {
            places.push(Place {
                name: name.to_owned(),
                address: address.to_owned(),
                kind,
                is_mounted,
                folder: None,
            });
        }
    };
    // A volume, its address and how far its line is set in, until it is known whether a mount
    // that stands for it follows.
    let mut volume: Option<(&str, Option<&str>, usize)> = None;
    let entry = |line, kind| {
        let line: &str = line;
        line.strip_prefix(kind)
            .and_then(|rest: &str| rest.split_once("): "))
    };
    let mut pass = |volume: Option<(&str, Option<&str>, usize)>| {
        if let Some((name, Some(address), _)) = volume {
            add(name, address, false);
        }
    };
    let mut mounts = Vec::new();
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        let line = line.trim();
        if let Some((_, name)) = entry(line, "Volume(") {
            pass(volume.take());
            volume = Some((name, None, indent));
        } else if let Some(address) = line.strip_prefix("activation_root=") {
            if let Some(volume) = &mut volume {
                volume.1 = Some(address);
            }
        } else if let Some((_, mount)) = entry(line, "Mount(") {
            if volume.is_some_and(|volume| indent > volume.2) {
                volume = None;
            }
            pass(volume.take());
            mounts.push(mount.rsplit_once(" -> ").unwrap_or((mount, "")));
        } else if entry(line, "Drive(").is_some() {
            pass(volume.take());
        }
    }
    pass(volume);
    for (name, address) in mounts {
        add(name, address, true);
    }
    places
}
