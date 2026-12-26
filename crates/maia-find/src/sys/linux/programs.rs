//! Programs, by what the kernel tells of each in `/proc`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::work::Cancel;
use maia_base::{files, people};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, getuid, pidfd_open, pidfd_send_signal};

use crate::holders::{Hold, How, Process};
use crate::parallel;

/// The kernel's files about a process are a page or so.
const LONGEST: u64 = 64 << 10;

fn about(pid: u32, what: &str) -> PathBuf {
    PathBuf::from(format!("/proc/{pid}/{what}"))
}

/// The process numbered `pid`. Of one that ended and was not taken leave of there is nothing.
pub(crate) fn read(pid: u32) -> Option<Process> {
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
    Some(Process {
        pid,
        start,
        name: name.to_owned(),
        is_mine: uid == getuid().as_raw(),
        owner: Some(people::name(people::users(), uid)),
    })
}

/// Asks `it` to end, or with `force` ends it: see [`Process`].
pub(crate) fn stop(it: &Process, force: bool, patience: Duration) -> bool {
    let Some(pid) = i32::try_from(it.pid).ok().and_then(Pid::from_raw) else {
        return true;
    };
    // From here on this means one process, whatever becomes of its number.
    let process = match pidfd_open(pid, PidfdFlags::empty()) {
        Ok(process) => process,
        Err(error) => return error == Errno::SRCH,
    };
    if !it.is_alive() {
        return true;
    }
    let signal = if force { Signal::KILL } else { Signal::TERM };
    if pidfd_send_signal(&process, signal).is_err() {
        return !it.is_alive();
    }
    let patience = Timespec {
        tv_sec: patience.as_secs() as i64,
        tv_nsec: patience.subsec_nanos().into(),
    };
    // Readable once it ended. When the wait itself fails, the look afterwards still counts.
    let _ = poll(&mut [PollFd::new(&process, PollFlags::IN)], Some(&patience));
    !it.is_alive()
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

/// The programs that use one of `paths` or something in them, and how: the first use found of
/// each.
pub(crate) fn holding(paths: &[PathBuf], cancel: &Cancel) -> Vec<(Process, Hold)> {
    holding_of(paths, &all(), cancel)
}

/// The same of `pids`.
fn holding_of(paths: &[PathBuf], pids: &[u32], cancel: &Cancel) -> Vec<(Process, Hold)> {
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
        Some((read(pid)?, hold))
    };
    parallel::map(pids.len(), 4, cancel, look)
        .into_iter()
        .flatten()
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests;
