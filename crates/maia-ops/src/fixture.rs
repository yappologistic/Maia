//! A folder for one test, with a trash of its own and, where the machine has one, a second disk.

mod caseless;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::tool::Tools;

use crate::job::{Engine, Job, Outcome, Task};
use crate::place::Place;
use crate::trash::Trash;
use crate::undo::{Record, Stack};

pub(crate) struct Fixture {
    root: PathBuf,
    /// A folder on another file system.
    pub(crate) far: Option<PathBuf>,
    pub(crate) trash: Trash,
    pub(crate) engine: Engine,
    disk: Option<caseless::Disk>,
}

impl Fixture {
    pub(crate) fn new(name: &str) -> Self {
        Self::with_tools(name, Tools::system())
    }

    pub(crate) fn with_tools(name: &str, tools: Tools) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let temporary = std::env::temp_dir().canonicalize().unwrap();
        // A test that failed leaves its folder, and process numbers come round again.
        let (top, far) = loop {
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("maia-ops-{name}-{}-{next}", std::process::id());
            let (top, far) = (temporary.join(&name), Path::new("/dev/shm").join(&name));
            if far.exists() {
                continue;
            }
            match fs::create_dir(&top) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                made => {
                    made.unwrap();
                    break (top, fs::create_dir(&far).is_ok().then_some(far));
                }
            }
        };
        // The trash is beside what tests look at, not among it.
        let root = top.join("files");
        fs::create_dir(&root).unwrap();
        let far = far.filter(|far| {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(far).unwrap().dev() != fs::metadata(&root).unwrap().dev()
        });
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
        let mut f = Self::new(name);
        let top = f.root.parent().unwrap().to_owned();
        let at = top.join("caseless");
        fs::create_dir(&at).unwrap();
        f.disk = caseless::Disk::mount(&at);
        if f.disk.is_none() {
            eprintln!("no disk without case can be mounted: skipped");
            return None;
        }
        f.trash = Trash::at(&top.join("Trash"), std::slice::from_ref(&at));
        f.engine = Engine::new(f.trash.clone(), Tools::system(), Wake::none());
        Some((f, at))
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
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
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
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
                let bytes = fs::read(&path).unwrap();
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

/// Unmounts what a test mounted. A program that another test starts at this moment holds what is
/// open here until it runs, so a disk in use is asked again.
pub(crate) fn unmount(at: &Path) {
    let flags = rustix::mount::UnmountFlags::empty();
    until("the disk to be free", || {
        match rustix::mount::unmount(at, flags) {
            Err(rustix::io::Errno::BUSY) => false,
            done => {
                done.unwrap();
                true
            }
        }
    });
}

/// Waits for the job to be over without going past a question.
pub(crate) fn over(job: &Job) -> Outcome {
    until("the job", || job.is_finished());
    job.wait()
}
