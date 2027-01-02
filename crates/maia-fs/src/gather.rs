//! Reading places into listings, away from the frame: a folder, a few folders of a tree, or
//! everything below one.

use std::collections::HashSet;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::folder::{self, Kind, Names};
use maia_base::names;
use maia_base::work::{Cancel, CancelOnDrop, Pool, split, start};

use crate::listing::{About, Batch, Builder};
use crate::sys::about::about;
use crate::unseen::unseen;
use crate::walk::{Folder, Options, on_virtual, walk};

/// Most items collected below one folder: past it a list is of no use to a person, and each
/// costs some 70 bytes.
pub const MOST: u32 = 4_000_000;
/// Files of one folder asked about by one thread; fewer are not worth a second one.
const SHARE: u32 = 2_000;
/// Items sent on together while more are being found.
const TOGETHER: usize = 8_192;
/// Results nobody took yet, before those finding more wait.
const WAITING: usize = 64;

/// Reads the folder at `path`, whose items are kept as being in `below`. Big folders are asked
/// about on several threads.
pub fn read_folder(path: &Path, below: &Path) -> io::Result<Batch> {
    let open = folder::Folder::open(path, true)?;
    let mut names = Names::default();
    names.read(&open)?;
    let ask = |range: Range<u32>| {
        // One that is gone by now is left out.
        let one = |index| Some((index, about(&open, &names, index).ok()?));
        let range = range.start as usize..range.end as usize;
        range.filter_map(one).collect::<Vec<_>>()
    };
    let mut builder = Builder::default();
    // What is shown in a hidden folder that was opened is not hidden itself.
    let is_hidden = !below.as_os_str().is_empty() && open.is_hidden();
    builder.folder(below, is_hidden);
    let count = u32::try_from(names.len()).unwrap_or(u32::MAX);
    let unseen = unseen(&open, &names);
    for (index, mut about) in split(count, SHARE, ask).into_iter().flatten() {
        about.hidden |= unseen.contains(names.name(index));
        builder.item(names.name(index), &about);
    }
    Ok(builder.finish())
}

/// Reads those items of the folder at `path` that `called` has a name for, which is what they are
/// shown as. They are added to `builder` with their place on the disk.
pub fn read_named(
    path: &Path,
    called: impl Fn(&[u8]) -> Option<String>,
    builder: &mut Builder,
) -> io::Result<()> {
    let open = folder::Folder::open(path, true)?;
    let mut names = Names::default();
    names.read(&open)?;
    for index in 0..names.len() {
        let name = names.name(index);
        let Some(called) = called(name) else { continue };
        // One that is gone by now is left out.
        if let Ok(about) = about(&open, &names, index) {
            builder.placed(&called, path.join(names::os(name)), &about);
        }
    }
    Ok(())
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
        self.take_within(Duration::ZERO)
    }

    /// The next piece, if there is one before `patience` is at its end.
    pub fn take_within(&mut self, patience: Duration) -> Option<Piece> {
        if self.ended {
            return None;
        }
        let piece = match self.pieces.recv_timeout(patience) {
            Ok(piece) => piece,
            Err(RecvTimeoutError::Timeout) => return None,
            // It could not run to its end; what came is all there is.
            Err(RecvTimeoutError::Disconnected) => Piece::End { more: false },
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

/// What a folder says of those in it.
#[derive(Clone, Default)]
struct Above {
    is_hidden: bool,
    /// The names in it that it does not want shown.
    unseen: Arc<HashSet<Vec<u8>>>,
}

fn gather(
    root: &Path,
    options: &Options,
    choose: &impl Choose,
    to: &Sender,
    cancel: &Cancel,
) -> bool {
    let total = AtomicU32::new(0);
    // What is shown in a hidden folder that was opened is not hidden itself, but all that is in
    // one below it is.
    let visit = |folder: &mut Folder<'_>, above: &Above, found: &mut Found| {
        let is_unseen = || {
            let name = folder.path.file_name();
            name.is_some_and(|name| above.unseen.contains(name.as_encoded_bytes()))
        };
        let is_hidden =
            above.is_hidden || folder.depth > 0 && (folder.open.is_hidden() || is_unseen());
        found.builder.folder(folder.below_root(), is_hidden);
        let unseen = Arc::new(unseen(folder.open, folder.names));
        let here = Above {
            is_hidden,
            unseen: Arc::clone(&unseen),
        };
        for index in 0..folder.names.len() {
            if folder.names.what(index) == Kind::Folder && !choose.enter(folder, index) {
                folder.skip(index);
            }
            if !choose.may(folder, index) {
                continue;
            }
            let Ok(mut about) = about(folder.open, folder.names, index) else {
                continue;
            };
            let name = folder.names.name(index);
            about.hidden |= unseen.contains(name);
            if !choose.want(name, &about, folder) {
                continue;
            }
            if total.fetch_add(1, Ordering::Relaxed) >= MOST {
                cancel.cancel();
                return here;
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
        here
    };
    // An unreadable root has nothing below it to show.
    let rest = walk(root, options, cancel, Above::default(), visit).unwrap_or_default();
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
    use crate::listing::{Item, Listing};
    use maia_base::can;
    use maia_testkit::{TempFolder, link};
    use std::fs;
    use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR};

    /// What is hidden, and what is in something hidden, of the folder and all below it.
    fn hidden(root: &Path) -> Vec<String> {
        let options = Options {
            hidden: true,
            other_disks: false,
            threads: 2,
        };
        let mut gather = Gather::below(root.to_owned(), options, All, Wake::none());
        let mut listing = Listing::new(root);
        while let Some(piece) = gather.take_within(Duration::from_secs(20)) {
            if let Piece::Part(batch) = piece {
                listing.push(batch);
            }
        }
        let all = (0..listing.end()).filter_map(|id| Some((listing.path(id)?, listing.item(id)?)));
        let all = all.filter(|(_, item)| item.is_hidden() || item.is_inside_hidden());
        let below = |path: PathBuf| path.strip_prefix(root).unwrap().display().to_string();
        let mut all: Vec<String> = all.map(|(path, _)| below(path)).collect();
        all.sort();
        all
    }

    /// A file `.hidden` in a folder names what it does not want shown, here and in what is listed
    /// with all below it.
    #[test]
    fn a_folder_has_a_list_of_what_is_not_shown() {
        let dir = tree();
        let root = dir.path();
        fs::write(root.join(".hidden"), "a\r\n\ntop\nnot there\nb\n").unwrap();
        let slash = |names: &[&str]| -> Vec<String> {
            let names = names
                .iter()
                .map(|name| name.replace('/', MAIN_SEPARATOR_STR));
            names.collect()
        };
        let all = if can::LISTS_HIDE {
            slash(&[".hidden", "a", "a/b", "a/b/deep.txt", "top"])
        } else if can::DOTS_HIDE {
            slash(&[".hidden"])
        } else {
            Vec::new()
        };
        assert_eq!(hidden(root), all);
        let mut listing = Listing::new(root);
        listing.push(read_folder(root, Path::new("")).unwrap());
        let own = (0..listing.end()).filter_map(|id| listing.item(id));
        let own = own.filter(Item::is_hidden).count();
        assert_eq!(
            own,
            all.iter()
                .filter(|name| !name.contains(MAIN_SEPARATOR))
                .count()
        );
        // A name in it stands for that one thing in that one folder, also where another is in it.
        fs::write(root.join(".hidden"), "deep.txt\nA\nto\n").unwrap();
        assert_eq!(
            hidden(root),
            slash(&[".hidden"][..usize::from(can::DOTS_HIDE)])
        );
    }

    /// The list could be anything: a folder, a pipe that nobody writes to, a file without end.
    #[test]
    fn a_strange_list_hides_nothing_and_holds_nobody_up() {
        let dir = tree();
        let list = dir.path().join(".hidden");
        fs::create_dir(&list).unwrap();
        fs::write(list.join("top"), "").unwrap();
        let count = || read_folder(dir.path(), Path::new("")).unwrap().len();
        assert_eq!(count(), 3);
        fs::remove_dir_all(&list).unwrap();
        link(Path::new("top"), &list);
        fs::write(dir.path().join("top"), "a\n").unwrap();
        assert_eq!(count(), 3);
        let shown = hidden(dir.path());
        assert!(!shown.contains(&"a".to_owned()), "{shown:?}");
        #[cfg(unix)]
        {
            fs::remove_file(&list).unwrap();
            let mkfifo = maia_base::tool::Tools::system().tool("mkfifo").unwrap();
            assert!(mkfifo.arg(&list).run().unwrap().ok());
            let (tell, told) = std::sync::mpsc::channel();
            let path = dir.path().to_path_buf();
            start("reader", move || {
                let count = read_folder(&path, Path::new("")).unwrap().len();
                tell.send(count).unwrap();
            });
            assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(3));
        }
    }

    fn tree() -> TempFolder {
        let folder = TempFolder::new();
        fs::create_dir_all(folder.path().join("a/b")).unwrap();
        fs::write(folder.path().join("a/b/deep.txt"), "12345").unwrap();
        fs::write(folder.path().join("top"), "1").unwrap();
        folder
    }

    #[test]
    fn named_items_are_shown_by_their_names_and_known_by_their_places() {
        let dir = tree();
        let root = Path::new("shell:somewhere");
        let mut builder = Builder::top();
        let called = |name: &[u8]| (name == b"top").then(|| "Letter.TXT".to_owned());
        read_named(dir.path(), called, &mut builder).unwrap();
        let mut listing = Listing::new(root);
        listing.push(builder.finish());
        assert_eq!(listing.end(), 1);
        let item = listing.item(0).unwrap();
        assert_eq!((item.name(), item.size()), (&b"Letter.TXT"[..], 1));
        assert_eq!(item.extension(), b"TXT");
        let place = dir.path().join("top");
        assert_eq!(listing.path(0), Some(place.clone()));
        assert_eq!(listing.find([place.as_path()]), [0]);
        assert!(!listing.forget(&[dir.path().join("a")]));
        assert!(listing.forget(&[place]) && listing.item(0).is_none());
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
            let path = item.path(Path::new("")).display().to_string();
            names.push(path.replace(MAIN_SEPARATOR, "/"));
        });
        names.sort();
        names
    }

    #[test]
    fn a_folder_is_read_with_what_its_links_lead_to() {
        let folder = tree();
        let root = folder.path().to_path_buf();
        if !link("a", &root.join("to-folder")) || !link("missing", &root.join("to-nothing")) {
            return;
        }
        let (listing, _) = all(Gather::folder(root.clone(), Wake::none()), &root);
        assert_eq!(names(&listing), ["a", "to-folder", "to-nothing", "top"]);
        listing.each(0..listing.end(), |_, item| match item.name() {
            b"to-folder" => assert!(item.is_folder() && item.is_link() && !item.is_broken()),
            b"to-nothing" => assert!(item.is_broken() && !item.is_folder() && !item.is_program()),
            b"top" => assert!(item.size() == 1 && item.modified().is_some()),
            _ => assert!(item.is_folder() && !item.is_link()),
        });
    }

    #[test]
    fn a_big_folder_is_read_whole() {
        let folder = tree();
        let root = folder.path().to_path_buf();
        for n in 0..3 * SHARE {
            fs::write(root.join(format!("f{n}")), "").unwrap();
        }
        assert_eq!(
            read_folder(&root, Path::new("")).unwrap().len(),
            3 * SHARE as usize + 2
        );
        assert!(read_folder(&root.join("top"), Path::new("")).is_err());
    }

    #[test]
    fn everything_below_comes_once_and_choices_hold() {
        struct Text;
        impl Choose for Text {
            fn may(&self, folder: &Folder<'_>, index: usize) -> bool {
                folder.names.name(index).ends_with(b".txt")
            }
        }
        let folder = tree();
        let root = folder.path().to_path_buf();
        let whole = Gather::below(root.clone(), Options::default(), All, Wake::none());
        let (listing, more) = all(whole, &root);
        let found = ["a", "a/b", "a/b/deep.txt", "top"];
        assert_eq!(
            (names(&listing), more),
            (found.map(String::from).to_vec(), false)
        );
        let text = Gather::below(root.clone(), Options::default(), Text, Wake::none());
        assert_eq!(names(&all(text, &root).0), ["a/b/deep.txt"]);
    }

    #[test]
    fn branches_come_back_under_their_names() {
        let folder = tree();
        let root = folder.path().to_path_buf();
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
    }
}
