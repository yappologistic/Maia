//! Being told what is done in folders, by the events that the system keeps of its file systems.
//! They come for a list of folders and all that is below them. So a folder below another one needs
//! no place on that list, and what is not watched is left out here. The system keeps files open for
//! each folder of the list and a program may have few of them, so it has to stay short.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, OsStr, OsString, c_char, c_void};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::watch::Told;
use crate::work::lock;

/// The system could not keep up: something is to be looked through again, or was dropped.
const LOST: u32 = 0x1 | 0x2 | 0x4 | 0x8;
/// The end of the events that are older than the stream.
const HISTORY_DONE: u32 = 0x10;
/// A folder that is watched was moved or removed.
const ROOT_CHANGED: u32 = 0x20;

/// Tells at once, of moved folders too, and of files by their names.
const HOW: u32 = 0x2 | 0x4 | 0x10;

#[repr(C)]
struct Context {
    version: isize,
    info: *const c_void,
    retain: unsafe extern "C" fn(*const c_void) -> *const c_void,
    release: unsafe extern "C" fn(*const c_void),
    describe: *const c_void,
}

type Callback = unsafe extern "C" fn(
    *const c_void,
    *const c_void,
    usize,
    *const *const c_char,
    *const u32,
    *const u64,
);

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    fn CFStringCreateWithFileSystemRepresentation(
        allocator: *const c_void,
        path: *const c_char,
    ) -> *const c_void;
    fn CFArrayCreate(
        allocator: *const c_void,
        values: *const *const c_void,
        count: isize,
        callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRelease(what: *const c_void);
}

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventsGetCurrentEventId() -> u64;
    fn FSEventStreamCreate(
        allocator: *const c_void,
        callback: Callback,
        context: *const Context,
        paths: *const c_void,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> *mut c_void;
    fn FSEventStreamSetDispatchQueue(stream: *mut c_void, queue: *mut c_void);
    fn FSEventStreamStart(stream: *mut c_void) -> u8;
    fn FSEventStreamStop(stream: *mut c_void);
    fn FSEventStreamInvalidate(stream: *mut c_void);
    fn FSEventStreamRelease(stream: *mut c_void);
}

unsafe extern "C" {
    fn dispatch_queue_create(name: *const c_char, kind: *const c_void) -> *mut c_void;
    fn dispatch_sync_f(
        queue: *mut c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
    fn dispatch_release(queue: *mut c_void);
}

/// Has the system tell what is done in folders.
#[derive(Debug)]
pub struct Watcher {
    shared: Arc<Shared>,
    news: Mutex<Receiver<News>>,
    stream: Mutex<Option<Stream>>,
}

/// What the callback has too.
#[derive(Debug)]
struct Shared {
    folders: Mutex<Folders>,
    tell: Sender<News>,
}

#[derive(Debug, Default)]
struct Folders {
    /// By their paths without links, which is how the system names them.
    watched: HashMap<PathBuf, Folder>,
    /// Their paths by their numbers.
    paths: HashMap<i32, PathBuf>,
    next: i32,
    /// Goes up with every folder that comes or goes.
    edition: u64,
    /// The newest event that was told.
    last: u64,
}

impl Folders {
    /// Those that are below no other one on the same disk.
    fn tops(&self) -> HashSet<PathBuf> {
        let is_top = |(path, folder): &(&PathBuf, &Folder)| {
            let mut above = path.ancestors().skip(1);
            !above.any(|it| {
                self.watched
                    .get(it)
                    .is_some_and(|it| it.disk == folder.disk)
            })
        };
        let tops = self.watched.iter().filter(is_top);
        tops.map(|(path, _)| path.clone()).collect()
    }
}

#[derive(Clone, Copy, Debug)]
struct Folder {
    number: i32,
    /// The disk it is on. One that is mounted in a folder has a place of its own on the list.
    disk: u64,
    /// The newest event at the time that it came: those before it are of no interest.
    since: u64,
}

#[derive(Debug)]
enum News {
    In(i32, Option<OsString>),
    Lost,
    End,
}

impl Watcher {
    /// Watches nothing yet.
    pub fn new() -> io::Result<Self> {
        let (tell, news) = channel();
        let folders = Folders {
            // SAFETY: the call takes nothing.
            last: unsafe { FSEventsGetCurrentEventId() },
            ..Folders::default()
        };
        let shared = Shared {
            folders: Mutex::new(folders),
            tell,
        };
        Ok(Self {
            shared: Arc::new(shared),
            news: Mutex::new(news),
            stream: Mutex::default(),
        })
    }

    /// Watches the folder at `path` too, and gives its number. Something may be told of it before
    /// this answers. A disk that does not answer keeps whoever asks.
    pub fn add(&self, path: &Path) -> io::Result<i32> {
        let path = path.canonicalize()?;
        let about = path.metadata()?;
        if !about.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let (number, edition) = {
            let mut folders = lock(&self.shared.folders);
            let number = folders.next;
            folders.next += 1;
            folders.edition += 1;
            let folder = Folder {
                number,
                disk: about.dev(),
                // SAFETY: the call takes nothing.
                since: unsafe { FSEventsGetCurrentEventId() },
            };
            folders.paths.insert(number, path.clone());
            folders.watched.insert(path, folder);
            (number, folders.edition)
        };
        self.renew(edition)?;
        Ok(number)
    }

    /// Lets go of the folder of this number.
    pub fn remove(&self, number: i32) {
        let mut folders = lock(&self.shared.folders);
        let Some(path) = folders.paths.remove(&number) else {
            return;
        };
        // Whoever asked for the same folder after that has it now.
        if folders
            .watched
            .get(&path)
            .is_some_and(|it| it.number == number)
        {
            folders.watched.remove(&path);
        }
        folders.edition += 1;
        let is_last = folders.watched.is_empty();
        drop(folders);
        // Events of the others keep coming, and the next stream is made without this one.
        if is_last {
            *lock(&self.stream) = None;
        }
    }

    /// Has a stream that knows every folder up to this edition of the list. When many are added
    /// at once, one new stream does for all of them.
    fn renew(&self, edition: u64) -> io::Result<()> {
        let mut stream = lock(&self.stream);
        if (stream.as_ref()).is_some_and(|stream| stream.edition >= edition) {
            return Ok(());
        }
        let folders = lock(&self.shared.folders);
        let tops = folders.tops();
        let (edition, last) = (folders.edition, folders.last);
        drop(folders);
        if tops.is_empty() {
            return Ok(());
        }
        if let Some(stream) = stream
            .as_mut()
            .filter(|stream| tops.is_subset(&stream.tops))
        {
            stream.edition = edition;
            return Ok(());
        }
        // The new one begins where the old one is, and that ends after it: nothing is missed.
        *stream = Some(Stream::new(tops, last, edition, &self.shared)?);
        Ok(())
    }

    /// Waits until something is told, [`end`](Self::end) is called or `longest` has passed. An
    /// error means that nothing will be told any more.
    pub fn wait(
        &self,
        longest: Option<Duration>,
        tell: &mut dyn FnMut(Told<'_>),
    ) -> io::Result<()> {
        let news = lock(&self.news);
        let first = match longest {
            Some(longest) => news.recv_timeout(longest),
            None => news.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let first = match first {
            Ok(first) => first,
            Err(RecvTimeoutError::Timeout) => return Ok(()),
            Err(RecvTimeoutError::Disconnected) => return Err(io::ErrorKind::BrokenPipe.into()),
        };
        for one in std::iter::once(first).chain(news.try_iter()) {
            match one {
                News::In(number, name) => tell(Told::In(number, name.as_deref())),
                News::Lost => tell(Told::Lost),
                News::End => return Ok(()),
            }
        }
        Ok(())
    }

    /// Has whoever waits stop waiting.
    pub fn end(&self) {
        // Nobody else has the other end.
        let _ = self.shared.tell.send(News::End);
    }

    /// Whether nothing was told that nobody has taken yet, as far as the system says.
    pub fn is_quiet(&self) -> bool {
        true
    }
}

impl Shared {
    /// Takes in one event.
    fn note(&self, path: &Path, flags: u32, event: u64) {
        let mut folders = lock(&self.folders);
        folders.last = folders.last.max(event);
        // Whoever listened is gone when this fails.
        let tell = |news| drop(self.tell.send(news));
        if flags & LOST != 0 {
            return tell(News::Lost);
        }
        if flags & HISTORY_DONE != 0 {
            return;
        }
        // One that was moved away has no number of its own.
        let is_new = |folder: &&Folder| flags & ROOT_CHANGED != 0 || event > folder.since;
        let of = |path: &Path| folders.watched.get(path).filter(is_new);
        if let Some(folder) = of(path) {
            tell(News::In(folder.number, None));
        }
        // It may have another name now, which the folder above shows.
        if let Some(folder) = path.parent().and_then(of) {
            tell(News::In(
                folder.number,
                path.file_name().map(OsStr::to_owned),
            ));
        }
    }
}

/// Called on the queue of the stream.
unsafe extern "C" fn on_events(
    _stream: *const c_void,
    shared: *const c_void,
    count: usize,
    paths: *const *const c_char,
    flags: *const u32,
    events: *const u64,
) {
    // SAFETY: the stream keeps this alive through `retain` for as long as it calls.
    let shared = unsafe { &*shared.cast::<Shared>() };
    for at in 0..count {
        // SAFETY: the system gives `count` of each, and paths that end in a nul.
        let (path, flags, event) = unsafe {
            (
                CStr::from_ptr(*paths.add(at)),
                *flags.add(at),
                *events.add(at),
            )
        };
        shared.note(Path::new(OsStr::from_bytes(path.to_bytes())), flags, event);
    }
}

unsafe extern "C" fn retain(shared: *const c_void) -> *const c_void {
    // SAFETY: it came from an `Arc` that is alive.
    unsafe { Arc::increment_strong_count(shared.cast::<Shared>()) };
    shared
}

unsafe extern "C" fn release(shared: *const c_void) {
    // SAFETY: it takes back what `retain` gave, once.
    unsafe { Arc::decrement_strong_count(shared.cast::<Shared>()) };
}

/// A running stream of events.
#[derive(Debug)]
struct Stream {
    running: *mut c_void,
    queue: *mut c_void,
    /// The folders it tells of, with all that is below them.
    tops: HashSet<PathBuf>,
    /// The newest list of folders that they do for.
    edition: u64,
}

// SAFETY: both can be used from any thread, and one at a time has them.
unsafe impl Send for Stream {}

impl Stream {
    fn new(
        tops: HashSet<PathBuf>,
        since: u64,
        edition: u64,
        shared: &Arc<Shared>,
    ) -> io::Result<Self> {
        let paths = List::new(&tops)?;
        let context = Context {
            version: 0,
            info: Arc::as_ptr(shared).cast(),
            retain,
            release,
            describe: null(),
        };
        // SAFETY: the list and the context live through the call, which copies the one and takes
        // a hold of its own on what the other leads to.
        let stream = unsafe {
            FSEventStreamCreate(
                null(),
                on_events,
                &raw const context,
                paths.0,
                since,
                0.0,
                HOW,
            )
        };
        if stream.is_null() {
            return Err(io::Error::other("the system watches no more folders"));
        }
        // SAFETY: the name ends in a nul and lives for ever. No kind means one after the other.
        let queue = unsafe { dispatch_queue_create(c"watched folders".as_ptr(), null()) };
        let made = Self {
            running: stream,
            queue,
            tops,
            edition,
        };
        let mut has_begun = false;
        // SAFETY: the stream is new, and ends before the queue does. `begin` is given a stream and
        // a place for its answer, which both outlive the call.
        unsafe {
            FSEventStreamSetDispatchQueue(stream, queue);
            let mut begun = (stream, &raw mut has_begun);
            dispatch_sync_f(queue, (&raw mut begun).cast(), begin);
        }
        if has_begun {
            Ok(made)
        } else {
            Err(io::Error::other("the system watches no more folders"))
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: nobody uses the stream after this. What it has of ours goes with its last call.
        // The queue itself never drops a stream, so it is not waited for by itself.
        unsafe {
            dispatch_sync_f(self.queue, self.running, end);
            dispatch_release(self.queue);
        }
    }
}

// A stream begins and ends on its queue, where one thing is done after the other. Ended from
// elsewhere, it could be telling something at that moment, with what it has of ours gone and the
// folders closed that the system keeps open for it.

/// Starts a stream, and says whether it runs.
///
/// # Safety
///
/// `begun` leads to a stream that has a queue, and to where the answer goes.
unsafe extern "C" fn begin(begun: *mut c_void) {
    // SAFETY: as the caller promises.
    unsafe {
        let (stream, has_begun) = *begun.cast::<(*mut c_void, *mut bool)>();
        *has_begun = FSEventStreamStart(stream) != 0;
    }
}

/// Ends a stream.
///
/// # Safety
///
/// It is one that nobody uses any more.
unsafe extern "C" fn end(stream: *mut c_void) {
    // SAFETY: as the caller promises.
    unsafe {
        FSEventStreamStop(stream);
        FSEventStreamInvalidate(stream);
        FSEventStreamRelease(stream);
    }
}

/// Paths as the system takes a list of them.
struct List(*const c_void);

impl List {
    fn new(paths: &HashSet<PathBuf>) -> io::Result<Self> {
        let mut texts = Vec::with_capacity(paths.len());
        for path in paths {
            let path = CString::new(path.as_os_str().as_bytes())?;
            // SAFETY: the path ends in a nul and lives through the call.
            let text = unsafe { CFStringCreateWithFileSystemRepresentation(null(), path.as_ptr()) };
            if !text.is_null() {
                texts.push(text);
            }
        }
        // SAFETY: there are as many as is said, and the list takes a hold of each.
        let list = unsafe {
            CFArrayCreate(
                null(),
                texts.as_ptr(),
                texts.len().cast_signed(),
                &raw const kCFTypeArrayCallBacks,
            )
        };
        for text in texts {
            // SAFETY: made above, and used by nobody but the list now.
            unsafe { CFRelease(text) };
        }
        if list.is_null() {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        Ok(Self(list))
    }
}

impl Drop for List {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and nobody else's.
        unsafe { CFRelease(self.0) };
    }
}
