//! Which disk is under a path, by the list of what is mounted.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use maia_base::mounts;
use maia_base::work::lock;

use crate::job::disks::Disk;

/// The disks under `paths`. A folder that nothing is mounted at is on none that is known.
pub(crate) fn under<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Disk> {
    let mut paths = paths.into_iter().peekable();
    if paths.peek().is_none() {
        return Vec::new();
    }
    let mounts = mounts::all();
    let real = |path: &'a Path| {
        let there = path
            .ancestors()
            .find_map(|at| maia_base::paths::real(at).ok());
        there.unwrap_or_else(|| path.to_owned())
    };
    let disk = |path| {
        let mount = mounts::holding(&mounts, &real(path));
        mount.map(|mount| mount.device.clone())
    };
    paths.filter_map(disk).collect()
}

/// Whether the disk turns. Each is asked once, as it can take the system a while to say.
pub(crate) fn turns(disk: &Disk) -> bool {
    static KNOWN: Mutex<Option<HashMap<Disk, bool>>> = Mutex::new(None);
    let mut known = lock(&KNOWN);
    let known = known.get_or_insert_default();
    *known.entry(disk.clone()).or_insert_with(|| {
        let mounts = mounts::all();
        let mount = mounts.iter().find(|mount| mount.device == *disk);
        mount.is_some_and(mounts::Mount::turns)
    })
}
