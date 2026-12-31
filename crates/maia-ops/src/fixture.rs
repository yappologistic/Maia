//! A folder for one test, with a trash of its own and, where the machine has one, a second disk.

#[cfg(target_os = "linux")]
#[path = "fixture/linux/mod.rs"]
mod disks;
#[cfg(not(target_os = "linux"))]
#[path = "fixture/others.rs"]
mod disks;

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use maia_base::files::is_in_use;
use maia_base::folder::Folder;
use maia_base::names::unfit;
use maia_base::tool::Tools;
use maia_base::{Wake, paths};
use maia_testkit::found;

pub(crate) use disks::Disk;

use crate::job::{Engine, Job, Outcome, Task};
use crate::place::Place;
use crate::trash::Trash;
use crate::undo::{Record, Stack};

/// What a file has in it that the disk without case takes and then, when asked, did not keep, as
/// a full server does.
pub(crate) const REFUSED: &str = "refused";
/// What a file begins with that such a disk gives only the first of, while it says that there is more.
pub(crate) const BROKEN_OFF: &str = "broken off";
/// What one begins with of which it says that all of it is a hole.
pub(crate) const NO_HOLE: &str = "no hole";
/// The name of a folder that takes "a" and "A" for two on such a disk.
pub(crate) const TELLS_CASE: &str = "tells case";

pub(crate) struct Fixture {
    root: PathBuf,
    /// A folder on another file system.
    pub(crate) far: Option<PathBuf>,
    pub(crate) trash: Trash,
    pub(crate) engine: Engine,
    disk: Option<Disk>,
}

impl Fixture {
    pub(crate) fn new(name: &str) -> Self {
        Self::with_tools(name, Tools::system())
    }

    pub(crate) fn with_tools(name: &str, tools: Tools) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let temporary = paths::real(&std::env::temp_dir()).unwrap();
        // A test that failed leaves its folder, and process numbers come round again.
        let (top, far) = loop {
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("maia-ops-{name}-{}-{next}", std::process::id());
            let top = temporary.join(&name);
            match fs::create_dir(&top) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                made => {
                    made.unwrap();
                    break (top, disks::elsewhere(&name));
                }
            }
        };
        // The trash is beside what tests look at, not among it.
        let root = top.join("files");
        fs::create_dir(&root).unwrap();
        let disk = |at: &Path| Folder::open(at, true).unwrap().id().unwrap().disk;
        let far = far.filter(|far| disk(far) != disk(&root) || fs::remove_dir(far).is_err());
        let trash = Trash::at(&top.join("Trash"), far.as_slice());
        Self {
            root,
            far,
            engine: Engine::new(trash.clone(), tools, Wake::none()),
            trash,
            disk: None,
        }
    }

    /// One whose `far` is a disk that takes "a" and "A" for one name. `None`, said, where that
    /// cannot be mounted.
    pub(crate) fn caseless(name: &str) -> Option<(Self, PathBuf)> {
        Self::with_disk(name, Disk::caseless)
    }

    /// One that is on such a disk itself, with its `far` as ever.
    pub(crate) fn on_caseless(name: &str) -> Option<Self> {
        let (mut f, at) = Self::caseless(name)?;
        let disks: Vec<PathBuf> = f.far.iter().chain([&at]).cloned().collect();
        f.trash = Trash::at(&f.root.with_file_name("Trash"), &disks);
        f.engine = Engine::new(f.trash.clone(), Tools::system(), Wake::none());
        f.root = at;
        Some(f)
    }

    /// Whether [`root`](Self::root) is that disk.
    pub(crate) fn is_caseless(&self) -> bool {
        self.disk.is_some()
    }

    /// The same with a disk whose clock goes in steps.
    pub(crate) fn slow_clock(name: &str) -> Option<(Self, PathBuf)> {
        Self::with_disk(name, Disk::slow_clock)
    }

    fn with_disk(name: &str, disk: impl Fn(&Path) -> Option<Disk>) -> Option<(Self, PathBuf)> {
        let mut f = Self::new(name);
        let top = f.root.parent().unwrap().to_owned();
        let at = top.join("disk");
        fs::create_dir(&at).unwrap();
        f.disk = Some(disk(&at)?);
        f.trash = Trash::at(&top.join("Trash"), std::slice::from_ref(&at));
        f.engine = Engine::new(f.trash.clone(), Tools::system(), Wake::none());
        Some((f, at))
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        // Each name for itself, as paths are written with another letter between them elsewhere.
        self.root.iter().chain(Path::new(name)).collect()
    }

    /// `far`, for a test that is about nothing else.
    pub(crate) fn other_disk(&self) -> Option<&PathBuf> {
        found("a second disk", self.far.as_ref())
    }

    /// The odder of two names, where the system takes it.
    pub(crate) fn odd<'a>(&self, name: &'a str, otherwise: &'a str) -> &'a str {
        if self.takes(name.as_ref()) {
            name
        } else {
            otherwise
        }
    }

    /// Whether the disk has room for something called `name`.
    pub(crate) fn takes(&self, name: &OsStr) -> bool {
        unfit(name).is_none() && {
            let at = self.root.join(name);
            fs::write(&at, "")
                .and_then(|()| fs::remove_file(at))
                .is_ok()
        }
    }

    pub(crate) fn place(&self, name: &str) -> Place {
        Place::new(&self.path(name)).unwrap()
    }

    pub(crate) fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        write(&path, text);
        path
    }

    pub(crate) fn folder(&self, name: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    pub(crate) fn read(&self, name: &str) -> String {
        read(&self.path(name))
    }

    /// Every path below the root, with what is in the files.
    pub(crate) fn tree(&self) -> Vec<String> {
        tree(&self.root)
    }

    /// Does `task` to its end.
    pub(crate) fn run(&self, task: Task) -> Outcome {
        self.engine.start(task, false).wait()
    }

    /// Does `task`, which must go well, and puts it on `stack`.
    pub(crate) fn done(&self, task: Task, stack: &mut Stack) -> Outcome {
        let outcome = self.run(task);
        assert!(outcome.is_ok(), "{:?}", outcome.problems);
        if let Some(record) = outcome.record.clone() {
            stack.record(record);
        }
        outcome
    }

    pub(crate) fn undo(&self, stack: &mut Stack) -> Outcome {
        let undoing = stack.undo().expect("something to undo");
        self.undoing(undoing, stack)
    }

    pub(crate) fn redo(&self, stack: &mut Stack) -> Outcome {
        let undoing = stack.redo().expect("something to redo");
        self.undoing(undoing, stack)
    }

    fn undoing(&self, undoing: crate::undo::Undoing, stack: &mut Stack) -> Outcome {
        let outcome = self.run(Task::Undo(undoing));
        let record = outcome.record.clone().expect("a record");
        assert!(!matches!(record, Record::New(_)));
        stack.record(record);
        outcome
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.disk.take());
        if std::thread::panicking() {
            // Left to be looked at.
            return;
        }
        let _ = fs::remove_dir_all(self.root.parent().unwrap());
        if let Some(far) = &self.far {
            let _ = fs::remove_dir_all(far);
        }
    }
}

pub(crate) fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub(crate) fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

pub(crate) fn tree(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let names = path.strip_prefix(root).unwrap().iter();
            let name = names.map(|name| name.to_string_lossy()).collect::<Vec<_>>();
            let name = name.join("/");
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                out.push(format!("{name}/"));
                folders.push(path);
            } else if kind.is_symlink() {
                out.push(format!(
                    "{name} -> {}",
                    fs::read_link(&path).unwrap().display()
                ));
            } else {
                let bytes = match fs::read(&path) {
                    // Windows shows nobody what it is writing itself.
                    Err(error) if is_in_use(&error) => b"in use".to_vec(),
                    bytes => bytes.unwrap(),
                };
                let text = String::from_utf8_lossy(&bytes);
                let short: String = text.chars().take(20).collect();
                out.push(format!("{name}: {short}"));
            }
        }
    }
    out.sort();
    out
}

pub(crate) fn until(what: &str, mut yes: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !yes() {
        assert!(
            // Generous: the computer may be building something else.
            begun.elapsed() < Duration::from_secs(180),
            "waited in vain for {what}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Waits for the job to be over without going past a question.
pub(crate) fn over(job: &Job) -> Outcome {
    until("the job", || job.is_finished());
    job.wait()
}

/// Gives the file at `path` a mode, where files have one.
#[cfg(unix)]
pub(crate) fn set_mode(path: &Path, mode: u32) {
    let mode = std::os::unix::fs::PermissionsExt::from_mode(mode);
    fs::set_permissions(path, mode).unwrap();
}

#[cfg(not(unix))]
pub(crate) fn set_mode(_: &Path, _: u32) {}

/// Whether the file at `path` has that mode, where files have one.
#[cfg(unix)]
pub(crate) fn has_mode(path: &Path, mode: u32) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o7777 == mode
}

#[cfg(not(unix))]
pub(crate) fn has_mode(path: &Path, _: u32) -> bool {
    path.exists()
}
