//! Programs, and which files the system says they have open.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use maia_base::folder::Kind;
use maia_base::own::programs as system;
use maia_base::paths::real;
use maia_base::work::{Cancel, lock};
use maia_fs::walk::{Folder, Options, walk};

use crate::holders::{Hold, How, Process};

/// Things in a folder that are asked about at most. The system tells who uses a file, not what a
/// program uses, so each has to be asked about.
const MOST: usize = 200_000;

/// The process numbered `pid`, unless it has ended or may not be asked.
pub(crate) fn read(pid: u32) -> Option<Process> {
    let it = system::read(pid)?;
    let name = it.path.file_name().unwrap_or_default();
    Some(Process {
        pid,
        start: it.start,
        name: name.to_string_lossy().into_owned(),
        is_mine: it.is_mine,
        owner: None,
    })
}

/// Asks `it` to end, or with `force` ends it: see [`Process`].
pub(crate) fn stop(it: &Process, force: bool, patience: Duration) -> bool {
    system::end(it.pid, it.start, force, patience)
}

/// Everything that runs, by number.
pub(super) struct Running(HashMap<u32, OsString>);

impl Running {
    pub(super) fn now() -> Self {
        Self(system::all().into_iter().collect())
    }

    /// The one numbered `pid`. Of one that may not be asked only the name is known.
    pub(super) fn get(&self, pid: u32) -> Option<Process> {
        read(pid).or_else(|| {
            Some(Process {
                pid,
                start: 0,
                name: self.0.get(&pid)?.to_string_lossy().into_owned(),
                is_mine: false,
                owner: None,
            })
        })
    }
}

/// The programs that use one of `paths` or something in them, and how: the first use found of
/// each.
pub(crate) fn holding(paths: &[PathBuf], cancel: &Cancel) -> Vec<(Process, Hold)> {
    let running = Running::now();
    let mut found: HashMap<u32, Hold> = HashMap::new();
    for asked in paths {
        // The system tells paths without links.
        let asked = &real(asked).unwrap_or_else(|_| asked.clone());
        for &pid in running.0.keys().filter(|&&pid| pid != std::process::id()) {
            let Some(path) = system::read(pid).map(|it| it.path) else {
                continue;
            };
            if let Ok(below) = path.strip_prefix(asked) {
                let below = below.to_path_buf();
                let how = How::Runs;
                found.entry(pid).or_insert(Hold { how, path, below });
            }
        }
        for (pid, how, path) in users(asked, cancel) {
            let below = path.strip_prefix(asked).unwrap_or(&path).to_path_buf();
            found.entry(pid).or_insert(Hold { how, path, below });
        }
    }
    let mut found: Vec<(Process, Hold)> = found
        .into_iter()
        .filter_map(|(pid, hold)| Some((running.get(pid)?, hold)))
        .collect();
    found.sort_by_key(|(process, _)| process.pid);
    found
}

/// Who has `asked` or something in it open.
fn users(asked: &Path, cancel: &Cancel) -> Vec<(u32, How, PathBuf)> {
    let of = |path: &Path, is_folder: bool| -> Vec<(u32, How, PathBuf)> {
        // A program that works in a folder has it open, and hardly any other does for long.
        let how = if is_folder { How::Inside } else { How::Open };
        let pids = system::users(path).into_iter();
        pids.map(|pid| (pid, how, path.to_path_buf())).collect()
    };
    let is_folder = asked.is_dir();
    let mut all = of(asked, is_folder);
    if is_folder {
        let count = AtomicUsize::new(0);
        let below = Mutex::new(Vec::new());
        let options = Options {
            other_disks: false,
            ..Options::default()
        };
        let visit = |folder: &mut Folder<'_>, (): &(), (): &mut ()| {
            for at in 0..folder.names.len() {
                let is_folder = match folder.names.what(at) {
                    Kind::Folder => true,
                    Kind::File => false,
                    _ => continue,
                };
                if cancel.is_cancelled() || count.fetch_add(1, Relaxed) >= MOST {
                    folder.skip_all();
                    return;
                }
                let users = of(&folder.path.join(folder.names.os(at)), is_folder);
                if !users.is_empty() {
                    lock(&below).extend(users);
                }
            }
        };
        // What cannot be read is not told.
        let _ = walk(asked, &options, cancel, (), visit);
        all.append(&mut lock(&below));
    }
    all
}
