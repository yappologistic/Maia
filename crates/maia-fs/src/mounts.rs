//! How fast the disk of a folder can be expected to be.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use maia_base::work::{lock, start};
use maia_base::{Wake, mounts, paths};
use serde::{Deserialize, Serialize};

/// What kind of storage a folder is on, which decides what is worth reading there unasked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DriveKind {
    /// Quick to read anywhere.
    #[default]
    Ssd,
    /// Turning, so slow to jump about on.
    Hdd,
    /// At the other end of a network.
    Network,
}

/// What kind of storage `path` is on. Asks each disk once, and can take long to answer.
pub fn kind_of(path: &Path) -> DriveKind {
    /// By the folders that disks appear in.
    static KNOWN: LazyLock<Mutex<HashMap<PathBuf, DriveKind>>> = LazyLock::new(Mutex::default);
    let all = mounts::all();
    if mounts::is_remote(&all, path) {
        return DriveKind::Network;
    }
    // A link may lead to another disk.
    let real = paths::real(path).unwrap_or_else(|_| path.to_path_buf());
    let Some(mount) = mounts::holding(&all, &real).filter(|mount| !mount.is_remote) else {
        return DriveKind::Network;
    };
    if let Some(&kind) = lock(&KNOWN).get(&mount.path) {
        return kind;
    }
    let kind = if mount.turns() {
        DriveKind::Hdd
    } else {
        DriveKind::Ssd
    };
    lock(&KNOWN).insert(mount.path.clone(), kind);
    kind
}

/// Kinds of storage by folder, for the frame: it never waits for a disk.
#[derive(Clone, Debug)]
pub struct DriveKinds {
    known: Arc<Mutex<HashMap<PathBuf, Option<DriveKind>>>>,
    generation: Arc<AtomicU64>,
    wake: Wake,
}

impl DriveKinds {
    /// Folders remembered; past it they are asked again.
    const MOST: usize = 4_096;

    /// None known. `wake` is called when more is.
    pub fn new(wake: Wake) -> Self {
        Self {
            known: Arc::default(),
            generation: Arc::default(),
            wake,
        }
    }

    /// What kind of storage `path` is on. Until that is known it counts as a network, where
    /// nothing is read unasked.
    pub fn of(&self, path: &Path) -> DriveKind {
        let mut known = lock(&self.known);
        if let Some(kind) = known.get(path) {
            return kind.unwrap_or(DriveKind::Network);
        }
        if known.len() >= Self::MOST {
            known.clear();
        }
        known.insert(path.to_path_buf(), None);
        drop(known);
        let (of, path) = (self.clone(), path.to_path_buf());
        start("drive kind", move || {
            let kind = kind_of(&path);
            lock(&of.known).insert(path, Some(kind));
            of.generation.fetch_add(1, Ordering::Relaxed);
            of.wake.wake();
        });
        DriveKind::Network
    }

    /// Changes whenever the kind of another drive is known.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }
}
