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
    /// By the folders that disks appear in, and what is there: another one may come.
    static KNOWN: LazyLock<Mutex<HashMap<(PathBuf, String), DriveKind>>> =
        LazyLock::new(Mutex::default);
    let all = mounts::all();
    if mounts::is_remote(&all, path) {
        return DriveKind::Network;
    }
    // A link may lead to another disk.
    let real = paths::real(path).unwrap_or_else(|_| path.to_path_buf());
    let Some(mount) = mounts::holding(&all, &real).filter(|mount| !mount.is_remote) else {
        return DriveKind::Network;
    };
    let disk = (
        mount.path.clone(),
        format!("{} {}", mount.device, mount.number),
    );
    if let Some(&kind) = lock(&KNOWN).get(&disk) {
        return kind;
    }
    let kind = if mount.turns() {
        DriveKind::Hdd
    } else {
        DriveKind::Ssd
    };
    lock(&KNOWN).insert(disk, kind);
    kind
}

/// Kinds of storage by folder, for the frame: it never waits for a disk.
#[derive(Clone, Debug)]
pub struct DriveKinds {
    asked: Arc<Mutex<Asked>>,
    generation: Arc<AtomicU64>,
    wake: Wake,
}

#[derive(Debug, Default)]
struct Asked {
    /// What is known of a folder, and in which round it was asked for last.
    folders: HashMap<PathBuf, (DriveKind, u64)>,
    /// Goes up when disks came or went, which has all folders asked for once more.
    round: u64,
    /// Held once more by each that is being found out.
    under_way: Arc<()>,
}

impl DriveKinds {
    /// Folders remembered; past it they are asked again.
    const MOST: usize = 4_096;

    /// None known. `wake` is called when more is.
    pub fn new(wake: Wake) -> Self {
        Self {
            asked: Arc::default(),
            generation: Arc::default(),
            wake,
        }
    }

    /// What kind of storage `path` is on. Until that is known it counts as a network, where
    /// nothing is read unasked.
    pub fn of(&self, path: &Path) -> DriveKind {
        self.ask(path, kind_of)
    }

    fn ask(&self, path: &Path, kind_of: fn(&Path) -> DriveKind) -> DriveKind {
        let mut asked = lock(&self.asked);
        let round = asked.round;
        let known = asked.folders.get(path).copied();
        if let Some((kind, _)) = known.filter(|(_, last)| *last == round) {
            return kind;
        }
        if asked.folders.len() >= Self::MOST {
            asked.folders.clear();
        }
        let kind = known.map_or(DriveKind::Network, |(kind, _)| kind);
        asked.folders.insert(path.to_path_buf(), (kind, round));
        // It goes when the work is over, or when that never begins.
        let under_way = Arc::clone(&asked.under_way);
        drop(asked);
        let (of, path) = (self.clone(), path.to_path_buf());
        start("drive kind", move || {
            of.answer(path, kind_of, round);
            drop(under_way);
        });
        kind
    }

    /// Whether all that was asked for is known.
    pub fn is_idle(&self) -> bool {
        Arc::strong_count(&lock(&self.asked).under_way) == 1
    }

    /// Finds out what kind of storage `path` is on, which was asked for in this round.
    fn answer(&self, path: PathBuf, kind_of: fn(&Path) -> DriveKind, round: u64) {
        let kind = kind_of(&path);
        let mut asked = lock(&self.asked);
        let known = asked.folders.get(&path);
        // Whoever asked later knows better, and what is known already is no news.
        if known.is_some_and(|&(known, last)| last > round || known == kind) {
            return;
        }
        asked.folders.insert(path, (kind, round));
        drop(asked);
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.wake.wake();
    }

    /// Disks came or went: what is known holds only until it is asked for again.
    pub fn look_again(&self) {
        lock(&self.asked).round += 1;
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    /// Changes whenever the kind of another drive is known.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn it_is_idle_once_the_kind_is_known() {
        /// The disk answers once this is let go.
        static SILENCE: Mutex<()> = Mutex::new(());
        let drives = DriveKinds::new(Wake::none());
        let another = drives.clone();
        let path = Path::new("/mnt/it");
        assert!(drives.is_idle());
        let when_let = |_: &Path| {
            drop(lock(&SILENCE));
            DriveKind::Hdd
        };
        let silence = lock(&SILENCE);
        assert_eq!(drives.ask(path, when_let), DriveKind::Network);
        assert!(!another.is_idle(), "whoever asks");
        drop(silence);
        let begun = Instant::now();
        while !drives.is_idle() {
            assert!(begun.elapsed() < Duration::from_secs(60), "it never ends");
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(drives.ask(path, when_let), DriveKind::Hdd);
        assert!(drives.is_idle(), "nothing is asked twice");
    }

    #[test]
    fn another_disk_in_the_same_folder_has_a_kind_of_its_own() {
        let drives = DriveKinds::new(Wake::none());
        let known = |path: &Path| lock(&drives.asked).folders[path];
        let is = |path: &Path, kind, round| {
            lock(&drives.asked)
                .folders
                .insert(path.into(), (kind, round));
        };
        let path = Path::new("/mnt/it");
        is(path, DriveKind::Hdd, 0);
        assert_eq!(drives.of(path), DriveKind::Hdd);
        let before = drives.generation();
        drives.look_again();
        assert!(drives.generation() > before, "views ask again");
        // Until that is known the old one stands, and is asked for once.
        assert_eq!(drives.of(path), DriveKind::Hdd);
        assert_eq!(known(path).1, 1);
        // A disk that answers late does not count any more.
        let path = Path::new("/mnt/other");
        is(path, DriveKind::Ssd, 1);
        drives.answer(path.into(), |_| DriveKind::Hdd, 0);
        assert_eq!(known(path).0, DriveKind::Ssd);
        drives.answer(path.into(), |_| DriveKind::Network, 1);
        assert_eq!(known(path).0, DriveKind::Network);
    }
}
