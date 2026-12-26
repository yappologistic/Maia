//! The programs that know archives, and how they are spoken to: `bsdtar` for nearly all of them,
//! `7z` for what bsdtar cannot decrypt or change.
//!
//! Neither ever sees a password among its arguments, where every user of the machine could read
//! it: they get it on their input. Names go to bsdtar in a file it reads, so that none is taken
//! for an option and there may be any number of them.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

use maia_base::names::from_bytes;
use maia_base::tool::{Tool, Tools};

use super::make::Format;
use super::names::{SINGLE, ends, ends_in};
use crate::sys::archives;

/// Given to bsdtar when there is no password: a locked archive then fails at once, where it
/// would ask again and again, for seconds each time. It is no secret.
const NO_PASSWORD: &str = "maia: no password given";
/// What bsdtar says of a lock that only 7z can open.
const NOT_SUPPORTED: &str = "encrypted, but currently not supported";

/// Whether archives can be read and made here at all.
pub fn available(tools: &Tools) -> bool {
    tools.have("bsdtar")
}

/// Whether an archive of this `format` can be made with a password.
pub fn can_lock(format: Format, tools: &Tools) -> bool {
    let takes_seven = format == Format::Seven || archives::ONLY_STREAMS;
    format.takes_password() && (!takes_seven || seven(tools).is_ok())
}

pub(super) fn missing(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, text)
}

/// What is said when there is no program for archives.
pub const NEEDS: &str =
    "Archives need bsdtar, which most systems have as libarchive-tools or bsdtar";

/// `bsdtar`, with English dates to be read and names left as they are.
pub(super) fn bsdtar(tools: &Tools) -> io::Result<Tool> {
    let tool = tools.tool("bsdtar").map_err(|_| missing(NEEDS))?;
    Ok(tool.env("LC_ALL", archives::LANGUAGE))
}

/// `bsdtar` for reading an archive that may be locked.
pub(super) fn reading(tools: &Tools, password: Option<&Secret>) -> io::Result<Tool> {
    let tool = bsdtar(tools)?;
    Ok(match password {
        Some(_) => tool,
        None => tool.args(["--passphrase", NO_PASSWORD]),
    })
}

/// `7z`, by whichever name it is installed.
pub(super) fn seven(tools: &Tools) -> io::Result<Tool> {
    let found = ["7z", "7zz", "7za"]
        .into_iter()
        .find_map(|name| tools.tool(name).ok());
    let tool = found.ok_or_else(|| missing("An archive with a password needs 7z"))?;
    let tool = tool.env("LC_ALL", archives::LANGUAGE);
    Ok(tool.args(archives::SEVEN))
}

/// A program that writes what is in the one compressed file `archive` to its output.
pub(super) fn unpacker(tools: &Tools, archive: &Path) -> io::Result<Tool> {
    if let Ok(tool) = tools.tool("bsdcat") {
        return Ok(tool.arg("--").arg(archive));
    }
    let name = archive.file_name().unwrap_or_default();
    let known = SINGLE.iter().find(|(ending, _)| ends(name, ending));
    if let Some(tool) = known.and_then(|(_, program)| tools.tool(program).ok()) {
        return Ok(tool.args(["-dc", "--"]).arg(archive));
    }
    let needs = format!("Opening this archive needs {}", archives::UNPACKER);
    let tool = seven(tools).map_err(|_| missing(&needs))?;
    Ok(tool.args(["e", "-so", "-bsp0", "--"]).arg(archive))
}

/// Archives that 7z decrypts at once, where bsdtar takes seconds to refuse a wrong password.
pub(super) fn suits_seven(archive: &Path) -> bool {
    let kinds: [&[u8]; 6] = [b".zip", b".7z", b".jar", b".apk", b".cbz", b".xpi"];
    ends_in(archive.file_name().unwrap_or_default(), &kinds)
}

/// A list of names for a program to read.
#[derive(Debug)]
pub(super) struct Names(Vec<u8>);

impl Names {
    /// Each name ended by `end`.
    pub(super) fn new<N: AsRef<OsStr>>(names: impl IntoIterator<Item = N>, end: u8) -> Self {
        let mut list = Vec::new();
        for name in names {
            list.extend(name.as_ref().as_encoded_bytes());
            list.push(end);
        }
        Self(list)
    }

    /// Gives it to `tool`, as its next argument.
    pub(super) fn hand_to(self, tool: Tool) -> io::Result<Tool> {
        tool.file("", &self.0)
    }
}

/// `path` as a pattern that fits only itself, and what is in it.
pub(super) fn literal(path: &Path) -> OsString {
    let path = archives::stored(path);
    let mut out = Vec::with_capacity(path.len());
    for &byte in path.as_encoded_bytes() {
        if b"*?[]\\^$".contains(&byte) {
            out.push(b'\\');
        }
        out.push(byte);
    }
    from_bytes(out)
}

/// A password. It is never shown, not even in a trace, and wiped when it is dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Vec<u8>);

impl Secret {
    /// `None` for one that the programs could not be told: they read it as one line.
    pub fn new(password: &str) -> Option<Self> {
        let whole = !password.is_empty() && !password.contains(['\n', '\r', '\0']);
        whole.then(|| Self(password.as_bytes().to_vec()))
    }

    /// As a program is told it, `times` over: 7z asks a second time to be sure.
    pub(super) fn told(&self, times: usize) -> Vec<u8> {
        let mut told = Vec::with_capacity((self.0.len() + 1) * times);
        for _ in 0..times {
            told.extend_from_slice(&self.0);
            told.push(b'\n');
        }
        told
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        // The hint keeps the write from being optimised away.
        std::hint::black_box(&self.0);
    }
}

/// What a password would help with. It is found in an [`io::Error`] by [`Lock::of`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// One has to be given.
    NeedsPassword,
    /// The one given is not it.
    WrongPassword,
}

impl std::fmt::Display for Lock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NeedsPassword => "Password-protected",
            Self::WrongPassword => "Wrong password",
        })
    }
}

impl std::error::Error for Lock {}

impl Lock {
    /// Whether `error` says that an archive is locked.
    pub fn of(error: &io::Error) -> Option<Self> {
        error.get_ref()?.downcast_ref::<Self>().copied()
    }

    pub(super) fn error(password: Option<&Secret>) -> io::Error {
        io::Error::other(match password {
            Some(_) => Self::WrongPassword,
            None => Self::NeedsPassword,
        })
    }
}

/// Whether bsdtar gave up on a lock that 7z may open.
pub(super) fn is_for_seven(error: &io::Error) -> bool {
    error.to_string().contains(NOT_SUPPORTED)
}

/// What bsdtar says of a zip whose bytes make no sense, in small letters.
const GARBLED: [&str; 5] = [
    "zip bad crc",
    "zip bad authentication code",
    "zip decompression failed",
    "zip compressed data is wrong size",
    "zip uncompressed data is wrong size",
];

/// What a program's complaints come down to: a password it wants or refuses, or else the first
/// thing it said, as what follows is of no more use ("Error exit delayed from previous errors").
pub(super) fn complaint(said: &str, password: Option<&Secret>) -> io::Error {
    const PROMPTS: [&str; 4] = [
        "Enter passphrase:",
        "Enter password (will not be echoed):",
        "Verify password (will not be echoed) :",
        "Enter password:",
    ];
    // These name the password whatever went wrong.
    let mut said = said.to_owned();
    for prompt in PROMPTS {
        said = said.replace(prompt, "");
    }
    let lower = said.to_lowercase();
    let about = lower.contains("passphrase") || lower.contains("password");
    // The old way to lock a zip has one byte to tell a wrong password by, so one in 256 is only
    // found out by what comes of it.
    let garbled = password.is_some() && GARBLED.iter().any(|what| lower.contains(what));
    if (about || garbled) && !lower.contains(NOT_SUPPORTED) {
        return Lock::error(password);
    }
    let first = said.lines().map(str::trim).find(|line| !line.is_empty());
    let first = first.unwrap_or("It could not be read");
    // It may come after the name the program was at: "x notes.txt", "a notes.txtbsdtar: ".
    let named = ["bsdtar: ", "bsdcat: ", "tar.exe: "];
    let first = match named.iter().find_map(|name| first.split_once(name)) {
        Some((_, after)) => after,
        None => first
            .strip_prefix("x ")
            .or(first.strip_prefix("a "))
            .unwrap_or(first),
    };
    io::Error::other(first.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complaints_come_down_to_what_matters() {
        let secret = Secret::new("s");
        let said = |text: &str, password| complaint(text, password).to_string();
        assert_eq!(
            said("bsdtar: Incorrect passphrase\n", None),
            "Password-protected"
        );
        assert_eq!(
            said("bsdtar: Incorrect passphrase\n", secret.as_ref()),
            "Wrong password"
        );
        let full = "Enter passphrase:bsdtar: a.txt: No space left on device\nbsdtar: Error exit\n";
        assert_eq!(
            said(full, secret.as_ref()),
            "a.txt: No space left on device"
        );
        assert_eq!(said("a b.txtbsdtar: No room\n", None), "No room");
        assert_eq!(said("a b.txttar.exe: No room\r\n", None), "No room");
        assert_eq!(said("x b.txt: No room\n", None), "b.txt: No room");
        assert_eq!(said("", None), "It could not be read");
        assert_eq!(
            Lock::of(&complaint("Wrong password?", None)),
            Some(Lock::NeedsPassword)
        );
        assert_eq!(Lock::of(&io::Error::other("x")), None);
        let other = complaint(
            "x: encrypted, but currently not supported (passphrase)",
            None,
        );
        assert!(is_for_seven(&other) && Lock::of(&other).is_none());
    }

    #[test]
    fn a_secret_stays_one() {
        for bad in ["", "two\nlines", "a\0b", "x\r"] {
            assert_eq!(Secret::new(bad), None);
        }
        let secret = Secret::new("hunter2").unwrap();
        assert!(!format!("{secret:?}").contains("hunter"));
        assert_eq!(secret.told(2), b"hunter2\nhunter2\n");
    }
}
