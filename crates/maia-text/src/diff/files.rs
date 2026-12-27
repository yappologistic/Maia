//! How two files differ, as git tells it. It takes any two, in a repository or not.

use std::fmt;
use std::io::{self, Read};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use maia_base::files::open_plain;
use maia_base::names;
use maia_base::paths;
use maia_base::pipes::{self, Ending, Listener};
use maia_base::say;
use maia_base::tool::{Running, Tools};
use maia_base::work::Cancel;

use super::{Diff, MOST_LINES};

/// The largest file that is compared. For more, git needs a multiple of it in memory.
const LARGEST: u64 = 128 << 20;
/// Bytes that are read of a diff.
const MOST_BYTES: usize = 32 << 20;
/// Files as large as this may take a while.
const PATIENCE: Duration = Duration::from_mins(2);

/// Why two files were not compared.
#[derive(Debug)]
pub enum Refused {
    /// They differ, and are no text.
    Binary,
    /// One is too large.
    TooLarge,
    /// One cannot be read, or is no file.
    Unreadable,
    /// There is no git.
    NoGit,
    /// Nobody wants to know any more.
    Cancelled,
    /// git could not do it.
    Failed(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Binary => "They’re binary files, and they differ",
            Self::TooLarge => "One of them is too large to compare",
            Self::Unreadable => "Can’t read one of them",
            Self::NoGit => "Comparing files needs git",
            Self::Cancelled => "Cancelled",
            Self::Failed(why) => why,
        })
    }
}

/// Compares two files: what the new one has and the old one has not was added. Without any
/// difference there is nothing in the diff. For a worker.
pub fn compare(old: &Path, new: &Path, tools: &Tools, cancel: &Cancel) -> Result<Diff, Refused> {
    // What a link leads to, not the link itself.
    let whole = |path: &Path| paths::real(path).map_err(|_| Refused::Unreadable);
    let (old, new) = (whole(old)?, whole(new)?);
    for path in [&old, &new] {
        // It would wait for a pipe without end.
        let file = open_plain(path).ok_or(Refused::Unreadable)?;
        let size = file.metadata().map_err(|_| Refused::Unreadable)?.len();
        if size > LARGEST {
            return Err(Refused::TooLarge);
        }
    }
    let tool = tools.tool("git").map_err(|_| Refused::NoGit)?;
    // No repository: its settings could name programs to run. And not on the disk of the files,
    // which may bring libraries for Windows to load into it.
    let tool = tool
        .within(paths::top(&paths::home()))
        .without_env("GIT_DIR")
        .without_env("GIT_WORK_TREE")
        .args([
            "-c",
            "core.quotePath=false",
            "-c",
            "core.autocrlf=false",
            "diff",
            "--no-index",
            "--no-color",
        ])
        .args(["--no-ext-diff", "--no-textconv", "--"])
        .args([&old, &new]);
    let failed = |error: io::Error| Refused::Failed(say::error(&error));
    let mut git = tool
        .start(Stdio::null(), Stdio::piped(), Stdio::piped())
        .map_err(failed)?;
    let out = read(&mut git, cancel)?;
    let is_cut = out.len() >= MOST_BYTES;
    let text = String::from_utf8_lossy(&out);
    // git says 1 when they differ, and also when it cannot read one.
    if text.is_empty() {
        let complaint = complaint(&mut git);
        let status = git.child.wait().map_err(failed)?;
        if status.success() {
            return Ok(Diff::default());
        }
        let words = complaint
            .lines()
            .next()
            .unwrap_or("git could not compare them");
        let words = words.strip_prefix("error: ").unwrap_or(words);
        return Err(Refused::Failed(words.to_owned()));
    }
    // Above the first hunk are the names, which the person has just picked.
    let start = if text.starts_with("@@ ") {
        Some(0)
    } else {
        text.find("\n@@ ").map(|at| at + 1)
    };
    match start.and_then(|start| text.get(start..)) {
        Some(hunks) => {
            let mut diff = Diff::read(hunks);
            diff.is_part |= is_cut;
            Ok(diff)
        }
        None if text.contains("Binary files ") => Err(Refused::Binary),
        // Only the right to run it differs, or one is empty and so is the other.
        None => Ok(Diff::default()),
    }
}

/// Reads what git prints, up to as much as is shown.
fn read(git: &mut Running, cancel: &Cancel) -> Result<Vec<u8>, Refused> {
    let begun = Instant::now();
    let failed = |error: io::Error| Refused::Failed(say::error(&error));
    let Some(pipe) = git.child.stdout.take() else {
        return Ok(Vec::new());
    };
    let mut pipe = Listener::new(pipe).map_err(failed)?;
    let mut ending = Ending::of(&git.child);
    let nap = Duration::from_millis(50);
    let (mut out, mut part, mut lines) = (Vec::new(), vec![0; 64 << 10], 0);
    while out.len() < MOST_BYTES && lines <= MOST_LINES + 100 {
        if cancel.is_cancelled() {
            return Err(Refused::Cancelled);
        }
        if begun.elapsed() > PATIENCE {
            return Err(Refused::Failed("Comparing them takes too long".to_owned()));
        }
        let read = match pipe.read(&mut part) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                pipes::wait(None, [&pipe], &mut ending, nap).map_err(failed)?;
                continue;
            }
            Err(_) => break,
        };
        if read == 0 {
            break;
        }
        let new = part.get(..read).unwrap_or_default();
        lines += memchr::memchr_iter(b'\n', new).count();
        out.extend_from_slice(new);
    }
    Ok(out)
}

fn complaint(git: &mut Running) -> String {
    let mut bytes = Vec::new();
    if let Some(pipe) = git.child.stderr.take() {
        let _ = pipe.take(4096).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The names of two files for a title, with the folders they are in when both are called the same.
pub fn title(old: &Path, new: &Path) -> String {
    let with_folder = |path: &Path| match path.parent() {
        Some(folder) if folder.file_name().is_some() => {
            format!("{}/{}", name(folder), name(path))
        }
        _ => names::shown(path),
    };
    if name(old) == name(new) {
        format!("{} → {}", with_folder(old), with_folder(new))
    } else {
        format!("{} → {}", name(old), name(new))
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    names::shown(name)
}
