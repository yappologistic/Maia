//! A disk that does not answer, as a share whose computer is off, and a screen without a computer.

use std::ffi::CString;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use maia_base::tool::{Running, Tool, Tools};
use rustix::mount::{MountFlags, UnmountFlags, mount, unmount};

use crate::needs::{MOUNTING, found, needs};

/// How long something may take that does not wait for the disk.
const SOON: Duration = Duration::from_secs(1);
/// After this the disk is gone, so that a test that waits for it comes to its end.
const GIVES_UP: Duration = Duration::from_secs(5);

/// Where a window of the whole program opens. Nobody sees it, and it is there on a computer
/// without a screen too.
#[derive(Debug)]
pub struct Screen {
    _server: Running,
    name: String,
}

impl Screen {
    /// A new one. `None` where the program for it is missing.
    pub fn open() -> Option<Self> {
        if !needs(&["Xvfb"]) {
            return None;
        }
        let server = Tools::system().tool("Xvfb").expect("a screen");
        // It takes a number that is free and says it once it listens.
        let server = server.args(["-displayfd", "1", "-screen", "0", "1280x800x24"]);
        let started = server.start(Stdio::null(), Stdio::piped(), Stdio::null());
        let mut server = started.expect("a screen");
        let mut number = String::new();
        let said = server.child.stdout.take().expect("its words");
        let read = BufReader::new(said).read_line(&mut number);
        read.expect("the number of the screen");
        Some(Self {
            _server: server,
            name: format!(":{}", number.trim()),
        })
    }

    /// Has the window of `tool` open on it.
    pub fn show(&self, tool: Tool) -> Tool {
        tool.without_env("WAYLAND_DISPLAY")
            .env("DISPLAY", &self.name)
    }
}

/// Whoever asks anything of it waits until it is dropped.
#[derive(Debug)]
pub struct SilentDisk {
    at: PathBuf,
    /// The end of the program that should be the disk. Nobody reads the questions; closing it
    /// ends the wait for all of them.
    fuse: Mutex<Option<File>>,
}

impl SilentDisk {
    /// Puts one over the folder `at`. `None` where this may not be mounted.
    pub fn mount(at: &Path) -> Option<Self> {
        found(MOUNTING, Self::over(at))
    }

    fn over(at: &Path) -> Option<Self> {
        let mut how = File::options();
        let fuse = how.read(true).write(true).open("/dev/fuse").ok()?;
        let number = fuse.as_raw_fd();
        let how = format!("fd={number},rootmode=40755,user_id=0,group_id=0");
        let how = CString::new(how).ok()?;
        mount("silent", at, "fuse", MountFlags::empty(), Some(&*how)).ok()?;
        Some(Self {
            at: at.to_owned(),
            fuse: Mutex::new(Some(fuse)),
        })
    }

    /// Does `work`, which has nothing to wait for.
    ///
    /// # Panics
    ///
    /// When it waited for the disk.
    pub fn is_not_waited_for<T>(&self, what: &str, work: impl FnOnce() -> T) -> T {
        let (over, is_over) = std::sync::mpsc::channel::<()>();
        let (made, took) = thread::scope(|scope| {
            scope.spawn(move || {
                if is_over.recv_timeout(GIVES_UP).is_err() {
                    close(&self.fuse);
                }
            });
            let begun = Instant::now();
            let made = work();
            let took = begun.elapsed();
            let _ = over.send(());
            (made, took)
        });
        assert!(took < SOON, "{what} waited {took:?} for a disk");
        made
    }

    /// Takes it away, which ends the wait of all who asked it.
    pub fn take_away(self) {}
}

fn close(fuse: &Mutex<Option<File>>) {
    let fuse = fuse.lock().unwrap_or_else(PoisonError::into_inner).take();
    drop(fuse);
}

impl Drop for SilentDisk {
    fn drop(&mut self) {
        // In this order: what asks next, once those that wait were let go, finds the folder below.
        let _ = unmount(&self.at, UnmountFlags::DETACH);
        close(&self.fuse);
    }
}
