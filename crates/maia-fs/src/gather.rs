//! Reading places into listings, away from the frame: a folder, a few folders of a tree, or
//! everything below one.

use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::work::{Cancel, CancelOnDrop, Pool, start, threads};
use rustix::fs::{AtFlags, CWD, FileType, Statx, StatxFlags, StatxTimestamp, statx};

use crate::listing::{About, Batch, Builder};
use crate::read::{Names, open_folder};
use crate::walk::{Folder, Options, on_virtual, walk};

/// Most items collected below one folder: past it a list is of no use to a person, and each
/// costs some 70 bytes.
pub const MOST: u32 = 4_000_000;
/// Files of one folder asked about by one thread; fewer are not worth a second one.
const SHARE: usize = 2_000;
/// Items sent on together while more are being found.
const TOGETHER: usize = 8_192;
/// Results nobody took yet, before those finding more wait.
const WAITING: usize = 64;

/// What is asked of each file, and no more.
const ASKED: StatxFlags = StatxFlags::TYPE
    .union(StatxFlags::MODE)
    .union(StatxFlags::UID)
    .union(StatxFlags::SIZE)
    .union(StatxFlags::MTIME)
    .union(StatxFlags::BTIME)
    .union(StatxFlags::ATIME);

fn time(stamp: StatxTimestamp) -> i64 {
    stamp
        .tv_sec
        .saturating_mul(1_000_000_000)
        .saturating_add(i64::from(stamp.tv_nsec))
}

fn has(about: &Statx, what: StatxFlags) -> bool {
    about.stx_mask & what.bits() != 0
}

/// What the file `name` in `folder` says about itself; a link says what its target does, or what
/// it does itself when that is missing.
pub fn about(folder: BorrowedFd<'_>, name: impl rustix::path::Arg + Copy) -> io::Result<About> {
    let own = statx(
        folder,
        name,
        AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT,
        ASKED,
    )?;
    let link = FileType::from_raw_mode(own.stx_mode.into()) == FileType::Symlink;
    let about = if link {
        statx(folder, name, AtFlags::NO_AUTOMOUNT, ASKED).unwrap_or(own)
    } else {
        own
    };
    let when = |flag, stamp| has(&about, flag).then(|| time(stamp));
    Ok(About {
        mode: about.stx_mode.into(),
        link,
        owner: about.stx_uid,
        size: about.stx_size,
        modified: when(StatxFlags::MTIME, about.stx_mtime),
        created: when(StatxFlags::BTIME, about.stx_btime),
        accessed: when(StatxFlags::ATIME, about.stx_atime),
    })
}

/// Reads the folder at `path`, whose items are kept as being in `below`. Big folders are asked
/// about on several threads.
pub fn read_folder(path: &Path, below: &Path) -> io::Result<Batch> {
    let open = open_folder(CWD, path, true)?;
    let mut names = Names::default();
    names.read(&open)?;
    let count = threads(8).min(names.len().div_ceil(SHARE)).max(1);
    let share = names.len().div_ceil(count).max(1);
    let ask = |part: usize| {
        let range = part * share..((part + 1) * share).min(names.len());
        // One that is gone by now is left out.
        let one = |index| Some((index, about(open.as_fd(), names.name_c(index)).ok()?));
        range.filter_map(one).collect::<Vec<_>>()
    };
    let mut builder = Builder::default();
    builder.folder(below);
    std::thread::scope(|scope| {
        let others: Vec<_> = (1..count)
            .map(|part| scope.spawn(move || ask(part)))
            .collect();
        let parts = std::iter::once(ask(0));
        let others = others
            .into_iter()
            .map(|other| other.join().unwrap_or_default());
        for (index, about) in parts.chain(others).flatten() {
            builder.item(names.name(index), &about);
        }
    });
    Ok(builder.finish())
}

/// Something that was read.
#[derive(Debug)]
pub enum Piece {
    /// The items of one folder, by its path below the root, or why they could not be read.
    Folder(PathBuf, io::Result<Batch>),
    /// Some of the items below the root.
    Part(Batch),
    /// All of them have been sent.
    End {
        /// There were more than [`MOST`], and the rest was left out.
        more: bool,
    },
}

/// Work that reads a place. Dropping it stops it.
#[derive(Debug)]
pub struct Gather {
    pieces: Receiver<Piece>,
    cancel: CancelOnDrop,
    begun: Instant,
    ended: bool,
}

/// How a reader of places tells which of the items below one it wants.
pub trait Choose: Send + Sync + 'static {
    /// Whether to look into the folder at `index`.
    fn enter(&self, folder: &Folder<'_>, index: usize) -> bool {
        let _ = (folder, index);
        true
    }

    /// Whether an item may be wanted, by its name alone. Asked before the file itself is.
    fn may(&self, folder: &Folder<'_>, index: usize) -> bool {
        let _ = (folder, index);
        true
    }

    /// Whether an item is wanted. `path` makes its whole path, for what needs it.
    fn want(&self, name: &[u8], about: &About, folder: &Folder<'_>) -> bool {
        let _ = (name, about, folder);
        true
    }
}

/// Everything.
#[derive(Clone, Copy, Debug)]
pub struct All;

impl Choose for All {}

impl Gather {
    fn begin(work: impl FnOnce(&Sender, &Cancel) + Send + 'static, wake: Wake) -> Self {
        let (tx, pieces) = sync_channel(WAITING);
        let cancel = Cancel::new();
        let theirs = cancel.clone();
        start("reading", move || {
            let sender = Sender { tx, wake };
            work(&sender, &theirs);
        });
        Self {
            pieces,
            cancel: CancelOnDrop(cancel),
            begun: Instant::now(),
            ended: false,
        }
    }

    /// Reads one folder.
    pub fn folder(path: PathBuf, wake: Wake) -> Self {
        Self::begin(
            move |to, _| {
                let read = read_folder(&path, Path::new(""));
                to.send(Piece::Folder(PathBuf::new(), read));
                to.send(Piece::End { more: false });
            },
            wake,
        )
    }

    /// Reads everything below `root` that `choose` wants, on several threads.
    pub fn below(root: PathBuf, options: Options, choose: impl Choose, wake: Wake) -> Self {
        Self::begin(
            move |to, cancel| {
                let more = !on_virtual(&root) && gather(&root, &options, &choose, to, cancel);
                to.send(Piece::End { more });
            },
            wake,
        )
    }

    /// The next piece, if there is one yet. After the end there is none.
    pub fn take(&mut self) -> Option<Piece> {
        if self.ended {
            return None;
        }
        let piece = match self.pieces.try_recv() {
            Ok(piece) => piece,
            Err(TryRecvError::Empty) => return None,
            // It could not run to its end; what came is all there is.
            Err(TryRecvError::Disconnected) => Piece::End { more: false },
        };
        self.ended = matches!(piece, Piece::End { .. });
        Some(piece)
    }

    /// Whether everything was taken.
    pub fn is_done(&self) -> bool {
        self.ended
    }

    /// How long ago it began.
    pub fn age(&self) -> Duration {
        self.begun.elapsed()
    }

    /// Stops it; what it sent already can still be taken.
    pub fn stop(&self) {
        self.cancel.0.cancel();
    }
}

struct Sender {
    tx: SyncSender<Piece>,
    wake: Wake,
}

impl Sender {
    /// Waits while the other side has too much to take in; false when it is gone.
    fn send(&self, piece: Piece) -> bool {
        let sent = self.tx.send(piece).is_ok();
        self.wake.wake();
        sent
    }
}

/// What one thread found and did not send yet; the rest goes when all are done.
struct Found {
    builder: Builder,
    sent: Instant,
}

impl Default for Found {
    fn default() -> Self {
        Self {
            builder: Builder::default(),
            sent: Instant::now(),
        }
    }
}

fn gather(
    root: &Path,
    options: &Options,
    choose: &impl Choose,
    to: &Sender,
    cancel: &Cancel,
) -> bool {
    let total = AtomicU32::new(0);
    let visit = |folder: &mut Folder<'_>, (): &(), found: &mut Found| {
        found.builder.folder(folder.below_root());
        for index in 0..folder.names.len() {
            if folder.names.what(index) == FileType::Directory && !choose.enter(folder, index) {
                folder.skip(index);
            }
            if !choose.may(folder, index) {
                continue;
            }
            let Ok(about) = about(folder.open, folder.names.name_c(index)) else {
                continue;
            };
            let name = folder.names.name(index);
            if !choose.want(name, &about, folder) {
                continue;
            }
            if total.fetch_add(1, Ordering::Relaxed) >= MOST {
                cancel.cancel();
                return;
            }
            found.builder.item(name, &about);
        }
        let late = found.sent.elapsed() > Duration::from_millis(40);
        if found.builder.len() >= TOGETHER || late && !found.builder.is_empty() {
            if !to.send(Piece::Part(found.builder.finish())) {
                cancel.cancel();
            }
            found.sent = Instant::now();
        }
    };
    // An unreadable root has nothing below it to show.
    let rest = walk(root, options, cancel, (), visit).unwrap_or_default();
    for mut found in rest.into_iter().filter(|found| !found.builder.is_empty()) {
        to.send(Piece::Part(found.builder.finish()));
    }
    total.load(Ordering::Relaxed) > MOST
}

/// Reads the folders of a tree as they are unfolded, a few at a time: unfolding everything can ask
/// for thousands at once.
#[derive(Debug)]
pub struct Branches {
    pool: Pool,
    pieces: Receiver<Piece>,
    tx: SyncSender<Piece>,
    wake: Wake,
    waiting: usize,
}

impl Branches {
    /// None yet.
    pub fn new(wake: Wake) -> Self {
        let (tx, pieces) = sync_channel(WAITING);
        Self {
            pool: Pool::new("tree", 4),
            pieces,
            tx,
            wake,
            waiting: 0,
        }
    }

    /// Asks for the folder `below` the root.
    pub fn read(&mut self, root: &Path, below: PathBuf) {
        let (path, tx, wake) = (root.join(&below), self.tx.clone(), self.wake.clone());
        self.waiting += 1;
        self.pool.run(move || {
            let read = read_folder(&path, &below);
            // Nobody waits for it once the place was left.
            let _ = tx.send(Piece::Folder(below, read));
            wake.wake();
        });
    }

    /// The next folder read, if there is one yet.
    pub fn take(&mut self) -> Option<(PathBuf, io::Result<Batch>)> {
        match self.pieces.try_recv() {
            Ok(Piece::Folder(below, read)) => {
                self.waiting = self.waiting.saturating_sub(1);
                Some((below, read))
            }
            _ => None,
        }
    }

    /// Folders asked for and not taken yet.
    pub fn waiting(&self) -> usize {
        self.waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::Listing;
    use std::fs;

    fn tree(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("maia-gather-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("a/b")).unwrap();
        fs::write(path.join("a/b/deep.txt"), "12345").unwrap();
        fs::write(path.join("top"), "1").unwrap();
        std::os::unix::fs::symlink("a", path.join("to-folder")).unwrap();
        std::os::unix::fs::symlink("missing", path.join("to-nothing")).unwrap();
        path
    }

    fn all(mut gather: Gather, root: &Path) -> (Listing, bool) {
        let mut listing = Listing::new(root);
        loop {
            match gather.take() {
                Some(Piece::Part(batch) | Piece::Folder(_, Ok(batch))) => listing.push(batch),
                Some(Piece::Folder(_, Err(error))) => panic!("{error}"),
                Some(Piece::End { more }) => return (listing, more),
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }

    fn names(listing: &Listing) -> Vec<String> {
        let mut names = Vec::new();
        listing.each(0..listing.end(), |_, item| {
            names.push(item.path(Path::new("")).display().to_string());
        });
        names.sort();
        names
    }

    #[test]
    fn a_folder_is_read_with_what_its_links_lead_to() {
        let root = tree("one");
        let (listing, _) = all(Gather::folder(root.clone(), Wake::none()), &root);
        assert_eq!(names(&listing), ["a", "to-folder", "to-nothing", "top"]);
        listing.each(0..listing.end(), |_, item| match item.name() {
            b"to-folder" => assert!(item.is_folder() && item.is_link() && !item.is_broken()),
            b"to-nothing" => assert!(item.is_broken() && !item.is_folder() && !item.is_program()),
            b"top" => assert!(item.size() == 1 && item.modified().is_some()),
            _ => assert!(item.is_folder() && !item.is_link()),
        });
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_big_folder_is_read_whole() {
        let root = tree("big");
        for n in 0..3 * SHARE {
            fs::write(root.join(format!("f{n}")), "").unwrap();
        }
        assert_eq!(
            read_folder(&root, Path::new("")).unwrap().len(),
            3 * SHARE + 4
        );
        assert!(read_folder(&root.join("top"), Path::new("")).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn everything_below_comes_once_and_choices_hold() {
        struct Text;
        impl Choose for Text {
            fn may(&self, folder: &Folder<'_>, index: usize) -> bool {
                folder.names.name(index).ends_with(b".txt")
            }
        }
        let root = tree("below");
        let whole = Gather::below(root.clone(), Options::default(), All, Wake::none());
        let (listing, more) = all(whole, &root);
        let found = ["a", "a/b", "a/b/deep.txt", "to-folder", "to-nothing", "top"];
        assert_eq!(
            (names(&listing), more),
            (found.map(String::from).to_vec(), false)
        );
        let text = Gather::below(root.clone(), Options::default(), Text, Wake::none());
        assert_eq!(names(&all(text, &root).0), ["a/b/deep.txt"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn branches_come_back_under_their_names() {
        let root = tree("branches");
        let mut branches = Branches::new(Wake::none());
        branches.read(&root, "a".into());
        branches.read(&root, "gone".into());
        let mut got = Vec::new();
        while branches.waiting() > 0 {
            match branches.take() {
                Some((below, read)) => got.push((below, read.map(|batch| batch.len()).ok())),
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        got.sort();
        assert_eq!(got, [("a".into(), Some(1)), ("gone".into(), None)]);
        fs::remove_dir_all(root).unwrap();
    }
}
