//! Programs, by what the kernel tells of each and what `lsof` says they have open.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use maia_base::own::programs as system;
use maia_base::work::Cancel;
use maia_base::{names, people};
use rustix::process::{Pid, Signal, getuid, kill_process};

use super::lsof::{self, Open};
use crate::holders::{Hold, How, Process};

/// How often it is looked whether a program has ended: the kernel tells only its parent.
const LOOK: Duration = Duration::from_millis(20);

/// The process numbered `pid`. Of one that ended and was not taken leave of there is nothing.
pub(crate) fn read(pid: u32) -> Option<Process> {
    let it = system::read(pid)?;
    Some(Process {
        pid,
        start: it.start,
        name: it.name,
        is_mine: it.uid == getuid().as_raw(),
        owner: Some(people::name(people::users(), it.uid)),
    })
}

/// Asks `it` to end, or with `force` ends it: see [`Process`].
pub(crate) fn stop(it: &Process, force: bool, patience: Duration) -> bool {
    let Some(pid) = i32::try_from(it.pid).ok().and_then(Pid::from_raw) else {
        return true;
    };
    if !it.is_alive() {
        return true;
    }
    let signal = if force { Signal::KILL } else { Signal::TERM };
    let begun = Instant::now();
    if kill_process(pid, signal).is_ok() {
        while it.is_alive() && begun.elapsed() < patience {
            std::thread::sleep(LOOK);
        }
    }
    !it.is_alive()
}

/// The programs that use one of `paths` or something in them, and how: what matters most of each.
pub(crate) fn holding(paths: &[PathBuf], cancel: &Cancel) -> Vec<(Process, Hold)> {
    // The system tells paths without links.
    let paths: Vec<PathBuf> = paths
        .iter()
        .map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()))
        .collect();
    let mine = getuid().as_raw().to_string();
    let mut programs: HashMap<u32, Option<Process>> = HashMap::new();
    let mut found: Vec<(Process, Hold)> = Vec::new();
    for Open {
        pid, place, name, ..
    } in lsof::list(&["-u", &mine], cancel)
    {
        let path = PathBuf::from(names::from_bytes(name));
        let below = paths.iter().find_map(|asked| path.strip_prefix(asked).ok());
        let Some(below) = below.map(Path::to_path_buf) else {
            continue;
        };
        let process = programs.entry(pid).or_insert_with(|| read(pid));
        let Some(process) = process.as_ref().filter(|_| pid != std::process::id()) else {
            continue;
        };
        let how = match &*place {
            "cwd" => How::Inside,
            "txt" if path.file_name().is_some_and(|name| name == &*process.name) => How::Runs,
            _ => How::Open,
        };
        let hold = Hold { how, path, below };
        match found.iter_mut().find(|(known, _)| known.pid == pid) {
            Some((_, known)) if rank(hold.how) < rank(known.how) => *known = hold,
            Some(_) => {}
            None => found.push((process.clone(), hold)),
        }
    }
    found.sort_by_key(|(process, _)| process.pid);
    found
}

fn rank(how: How) -> u8 {
    match how {
        How::Inside => 0,
        How::Runs => 1,
        How::Open => 2,
    }
}
