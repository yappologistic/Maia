use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::files;
use maia_base::work::Cancel;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, getuid, pidfd_open, pidfd_send_signal};

use crate::parallel;

/// The kernel's files about a process are a page or so.
const LONGEST: u64 = 64 << 10;

/// A program that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    /// Its number.
    pub pid: u32,
    /// When it started, in ticks since the machine did: a number used again is another process.
    pub start: u64,
    /// The program's name.
    pub name: String,
    /// Whose it is.
    pub uid: u32,
}

/// What a process does with a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// It has the file open.
    Open,
    /// It works in the folder.
    Inside,
    /// It is the program.
    Runs,
}

/// How a process uses what was asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    /// What it does.
    pub how: How,
    /// With what.
    pub path: PathBuf,
    /// The same from the folder that was asked about; empty for that itself.
    pub below: PathBuf,
}

impl Hold {
    /// "has beach.jpg open", "working in it".
    pub fn text(&self) -> String {
        let what = if self.below.as_os_str().is_empty() {
            "it".into()
        } else {
            self.below.display().to_string()
        };
        match self.how {
            How::Open => format!("has {what} open"),
            How::Inside => format!("working in {what}"),
            How::Runs => format!("running {what}"),
        }
    }
}

fn about(pid: u32, what: &str) -> PathBuf {
    PathBuf::from(format!("/proc/{pid}/{what}"))
}

impl Process {
    /// The process numbered `pid` as it is now; `None` when there is none, or only what is left
    /// of one that ended.
    pub fn read(pid: u32) -> Option<Self> {
        let stat = files::read_start(&about(pid, "stat"), LONGEST)?;
        let stat = String::from_utf8_lossy(&stat);
        // The name is between brackets and may have brackets in it.
        let (before, fields) = stat.rsplit_once(')')?;
        let short = before.split_once('(')?.1;
        let mut fields = fields.split_whitespace();
        if fields.next()? == "Z" {
            return None;
        }
        let start = fields.nth(18)?.parse().ok()?;
        let status = files::read_start(&about(pid, "status"), LONGEST)?;
        let status = String::from_utf8_lossy(&status);
        let uid = status.lines().find_map(|line| line.strip_prefix("Uid:"))?;
        let uid = uid.split_whitespace().next()?.parse().ok()?;
        // The kernel's name for it ends after 15 bytes; that of the file is whole.
        let file = std::fs::read_link(about(pid, "exe")).unwrap_or_default();
        let file = file.file_name().unwrap_or_default().to_string_lossy();
        let name = if file.starts_with(short) {
            file.strip_suffix(" (deleted)").unwrap_or(&file)
        } else {
            short
        };
        Some(Self {
            pid,
            start,
            name: name.to_owned(),
            uid,
        })
    }

    /// Whether it is of the person who runs Maia.
    pub fn is_mine(&self) -> bool {
        self.uid == getuid().as_raw()
    }

    /// Whether it still runs.
    pub fn is_alive(&self) -> bool {
        Self::read(self.pid).is_some_and(|now| now.start == self.start)
    }

    /// Asks it to end, or with `force` ends it, and waits as long as `patience` for that. True
    /// when it is gone. A process that got its number meanwhile is left alone, as is Maia.
    pub(super) fn stop(&self, force: bool, patience: Duration) -> bool {
        if self.pid == std::process::id() {
            return false;
        }
        let Some(pid) = i32::try_from(self.pid).ok().and_then(Pid::from_raw) else {
            return true;
        };
        // From here on this means one process, whatever becomes of its number.
        let process = match pidfd_open(pid, PidfdFlags::empty()) {
            Ok(process) => process,
            Err(error) => return error == Errno::SRCH,
        };
        if !self.is_alive() {
            return true;
        }
        let signal = if force { Signal::KILL } else { Signal::TERM };
        if pidfd_send_signal(&process, signal).is_err() {
            return !self.is_alive();
        }
        let patience = Timespec {
            tv_sec: patience.as_secs() as i64,
            tv_nsec: patience.subsec_nanos().into(),
        };
        // Readable once it ended. When the wait itself fails, the look afterwards still counts.
        let _ = poll(&mut [PollFd::new(&process, PollFlags::IN)], Some(&patience));
        !self.is_alive()
    }
}

/// The numbers of every process but Maia.
pub(super) fn all() -> Vec<u32> {
    let own = std::process::id();
    let number = |entry: std::fs::DirEntry| entry.file_name().to_str()?.parse().ok();
    let mut pids: Vec<u32> = std::fs::read_dir("/proc")
        .map(|entries| entries.flatten().filter_map(number).collect())
        .unwrap_or_default();
    pids.retain(|&pid| pid != own);
    pids.sort_unstable();
    pids
}

/// Where a link of the kernel leads, when that is a path that is still there.
fn target(link: &Path) -> Option<PathBuf> {
    let to = std::fs::read_link(link).ok()?;
    (to.is_absolute() && !to.as_os_str().as_encoded_bytes().ends_with(b" (deleted)")).then_some(to)
}

/// Which of `pids` use one of `paths` or something in them, and how: the first use found of each.
pub(super) fn holding(paths: &[PathBuf], pids: &[u32], cancel: &Cancel) -> Vec<(Process, Hold)> {
    // The kernel tells paths without links.
    let paths: Vec<PathBuf> = paths
        .iter()
        .map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()))
        .collect();
    let held = |link: &Path, how: How| {
        let path = target(link)?;
        let below = paths
            .iter()
            .find_map(|asked| path.strip_prefix(asked).ok())?;
        let below = below.to_path_buf();
        Some(Hold { how, path, below })
    };
    let look = |(): &mut (), at: usize| {
        let pid = *pids.get(at)?;
        let hold = held(&about(pid, "cwd"), How::Inside)
            .or_else(|| held(&about(pid, "exe"), How::Runs))
            .or_else(|| {
                let open = std::fs::read_dir(about(pid, "fd")).ok()?;
                open.flatten()
                    .take_while(|_| !cancel.is_cancelled())
                    .find_map(|open| held(&open.path(), How::Open))
            })?;
        Some((Process::read(pid)?, hold))
    };
    parallel::map(pids.len(), 4, cancel, look)
        .into_iter()
        .flatten()
        .flatten()
        .collect()
}
