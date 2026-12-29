//! The folders that Maia shows, among the windows that Windows knows to show folders.
//!
//! A program that wants a file shown calls `SHOpenFolderAndSelectItems`. Windows looks for a window
//! of that folder in its list, `IShellWindows`. When there is none it opens the folder with the
//! program that is set for folders, waits until its window is in the list, and hands it the files.
//! A program that opens folders and is not in the list keeps every such caller waiting for 20
//! seconds, and then the call fails.
//!
//! What was seen on Windows Server 2025 (10.0.26100):
//!
//! - Only windows of the class `SWC_BROWSER` are looked at, which is what Explorer's own are.
//! - The caller looks when a window comes into the list, and not when that window gets its folder a
//!   moment later. So the list has to know the folder before the window: `RegisterPending`. It knows the
//!   window by the thread that made it, which is not the one that puts it there.
//! - It does not hear of a window that came just before it began to listen, so a folder is put there
//!   again a few times.
//! - Explorer would look for a folder that it is given as text. So it gets the place, see [`item`].
//! - The desktop, the downloads and their like are several folders to it, so each is there several times.
//! - The caller waits for as long as the thread waits on which the window was made. This has one of
//!   its own, which waits for nothing of Maia.

mod entry;
mod item;

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::System::Threading::{GetCurrentThreadId, INFINITE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, SWC_BROWSER, ShellWindows};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetWindowThreadProcessId, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostThreadMessageW,
    QS_ALLINPUT, TranslateMessage, WM_NULL,
};
use windows::core::{ComObject, Result as Answer};

use crate::sys::system::apartment::Apartment;
use crate::sys::system::programs;
use crate::sys::system::wide::plain;
use crate::work::lock;
use entry::Entry;
use item::Item;

/// How long after a folder is shown it is put in the list once more.
const AGAIN: [Duration; 4] = [
    Duration::from_millis(300),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];
/// Files come one after the other. What came is handed on once no other has for this long.
const PAUSE: Duration = Duration::from_millis(60);
/// How often it is asked whether this is still wanted.
const LOOK: Duration = Duration::from_secs(5);
/// How long the end of Maia waits for the list to be cleared. Explorer keeps it, and may hang.
const PATIENCE: Duration = Duration::from_secs(1);

/// The folders that Maia shows, in the list of Windows until this is dropped.
#[derive(Debug)]
pub struct Shown {
    orders: Option<Sender<Vec<Arc<Item>>>>,
    thread: u32,
    ended: Receiver<()>,
}

impl Shown {
    /// Nothing is in the list yet. `show` gets the files that a program wants shown, all of one
    /// folder. It runs on the thread that callers wait for, so it only passes them on. Every few
    /// seconds `is_wanted` is asked: once it says no, the list is cleared until the next folders.
    pub fn new(
        show: impl Fn(Vec<PathBuf>) + Send + 'static,
        is_wanted: impl Fn() -> bool + Send + 'static,
    ) -> io::Result<Self> {
        let (orders, taken) = channel();
        let (end, ended) = channel();
        let (ready, thread) = channel();
        thread::Builder::new()
            .name("shown folders".into())
            .spawn(move || {
                // It is gone when the thread is, however that ends.
                let _end: Sender<()> = end;
                let Some(_shell) = Apartment::enter() else {
                    return;
                };
                // A thread takes messages once it has asked for one.
                pump(false);
                // SAFETY: it takes nothing.
                let _ = ready.send(unsafe { GetCurrentThreadId() });
                List::new(show, is_wanted).serve(&taken);
            })?;
        let thread = thread.recv().map_err(io::Error::other)?;
        Ok(Self {
            orders: Some(orders),
            thread,
            ended,
        })
    }

    /// Has these folders in the list and no other. Those that are there already are put there
    /// again, for a program may have begun to wait for one of them. The places of the folders are
    /// made here, on the thread that asks: no caller waits for that. A folder without one, which
    /// Windows cannot name, stays out.
    pub fn set(&self, folders: &[PathBuf]) {
        let Some(_shell) = Apartment::enter() else {
            return;
        };
        if let Some(orders) = &self.orders {
            let items = folders.iter().flat_map(|folder| Item::all(&plain(folder)));
            let _ = orders.send(items.map(Arc::new).collect());
            self.wake();
        }
    }

    fn wake(&self) {
        // SAFETY: it takes the number of a thread and no pointer. When that has ended it fails.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_NULL, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.orders = None;
        self.wake();
        let _ = self.ended.recv_timeout(PATIENCE);
    }
}

/// The files that a program chose, and when the last one came.
#[derive(Default)]
struct Chosen {
    files: Vec<PathBuf>,
    last: Option<Instant>,
}

/// The list of Windows as far as it is ours. It stays on one thread.
struct List<F: Fn(Vec<PathBuf>), W: Fn() -> bool> {
    windows: Option<IShellWindows>,
    folders: Vec<Arc<Item>>,
    /// What is in the list, by its number there. The window behind it is Maia's.
    ours: Vec<i32>,
    /// When the folders are put there again, the last time first.
    again: Vec<Instant>,
    chosen: Arc<Mutex<Chosen>>,
    show: F,
    is_wanted: W,
    /// When that is asked next, while something is in the list.
    look: Option<Instant>,
}

impl<F: Fn(Vec<PathBuf>), W: Fn() -> bool> List<F, W> {
    fn new(show: F, is_wanted: W) -> Self {
        Self {
            windows: None,
            folders: Vec::new(),
            ours: Vec::new(),
            again: Vec::new(),
            chosen: Arc::default(),
            show,
            is_wanted,
            look: None,
        }
    }

    /// Does what is asked for and answers callers, until nobody can ask any more.
    fn serve(&mut self, orders: &Receiver<Vec<Arc<Item>>>) {
        loop {
            // Whatever else is done here takes in messages, also the one that says there is an
            // order. So this is looked at last before it waits.
            match orders.try_recv() {
                Ok(folders) => {
                    self.folders = folders;
                    let now = Instant::now();
                    self.again = AGAIN.iter().rev().map(|&after| now + after).collect();
                    self.look = Some(now);
                    continue;
                }
                Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {}
            }
            let now = Instant::now();
            if self.look.is_some_and(|due| due <= now) {
                if (self.is_wanted)() {
                    self.look = Some(now + LOOK);
                    // An order came just now: nothing of it is in the list yet.
                    if self.again.len() == AGAIN.len() {
                        self.put();
                    }
                } else {
                    self.look = None;
                    self.again.clear();
                    self.folders.clear();
                    self.put();
                }
                continue;
            }
            if self.again.last().is_some_and(|&due| due <= now) {
                self.again.pop();
                // There is no window yet, or no folder: there was nothing to put again.
                self.put();
                continue;
            }
            let chosen = lock(&self.chosen).last.map(|last| last + PAUSE);
            if chosen.is_some_and(|due| due <= now) {
                let files = std::mem::take(&mut *lock(&self.chosen)).files;
                (self.show)(files);
                continue;
            }
            let next = [chosen, self.again.last().copied(), self.look];
            wait(next.into_iter().flatten().min());
            pump(true);
        }
        self.folders.clear();
        self.put();
    }

    /// Puts the folders in the list, and then takes out what was there of ours: a caller finds one
    /// at any time.
    fn put(&mut self) {
        let list = self.windows.clone();
        let before = std::mem::take(&mut self.ours);
        if !self.folders.is_empty() && self.enter().is_err() {
            // Explorer keeps the list. When it was started again, the list is another one.
            self.windows = None;
            let _ = self.enter();
        }
        // Not from another list: there the same numbers are windows of others.
        for cookie in before {
            if let Some(list) = &list {
                // SAFETY: it takes a number. One that is not known any more is refused.
                let _ = unsafe { list.Revoke(cookie) };
            }
        }
    }

    /// Puts each folder in the list. One that Windows refuses keeps no other out. An error when it
    /// refuses all of them, and then nothing of this is in the list.
    fn enter(&mut self) -> Answer<()> {
        let windows = if let Some(windows) = &self.windows {
            windows.clone()
        } else {
            // SAFETY: the shell is ready on this thread.
            let made: IShellWindows =
                unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }?;
            self.windows.insert(made).clone()
        };
        // While there is no window there is nothing that shows a folder.
        let Some(window) = programs::own_window() else {
            return Ok(());
        };
        self.ours = register(&windows, window, &self.folders, &self.chosen)?;
        Ok(())
    }
}

/// Has the `folders` that `window` shows in the list `windows`, as [`List::enter`] says. Gives their
/// numbers there.
fn register(
    windows: &IShellWindows,
    window: HWND,
    folders: &[Arc<Item>],
    chosen: &Arc<Mutex<Chosen>>,
) -> Answer<Vec<i32>> {
    let (mut ours, mut refused) = (Vec::new(), None);
    for folder in folders {
        let entry = Entry::new(Arc::clone(folder), number(window), Arc::clone(chosen));
        match register_one(windows, window, folder, entry) {
            Ok(cookie) => ours.push(cookie),
            Err(error) => refused = Some(error),
        }
    }
    match refused {
        Some(error) if ours.is_empty() => Err(error),
        _ => Ok(ours),
    }
}

fn register_one(windows: &IShellWindows, window: HWND, folder: &Item, entry: Entry) -> Answer<i32> {
    let entry: IWebBrowserApp = ComObject::new(entry).to_interface();
    let place = folder.place()?;
    let nowhere = VARIANT::default();
    // SAFETY: the places live until the calls are back. The window comes into the list with
    // its folder: the list knows first what the next window of that thread will show.
    unsafe {
        let thread = GetWindowThreadProcessId(window, None).cast_signed();
        let expected =
            windows.RegisterPending(thread, &raw const place, &raw const nowhere, SWC_BROWSER)?;
        let cookie = windows.Register(&entry, number(window), SWC_BROWSER);
        // What is expected becomes the window. Left alone, callers would wait for it.
        if cookie.as_ref().ok() != Some(&expected) {
            let _ = windows.Revoke(expected);
        }
        let cookie = cookie?;
        if let Err(error) = windows.OnNavigate(cookie, &raw const place) {
            let _ = windows.Revoke(cookie);
            return Err(error);
        }
        Ok(cookie)
    }
}

/// The number of a window as automation has it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Windows gives windows numbers of 32 bits"
)]
fn number(window: HWND) -> i32 {
    window.0 as usize as i32
}

/// Waits for a message, but not longer than until `due`.
fn wait(due: Option<Instant>) {
    let left = due.map(|due| due.saturating_duration_since(Instant::now()));
    let left = left.map_or(INFINITE, |left| {
        u32::try_from(left.as_millis() + 1).unwrap_or(INFINITE)
    });
    // SAFETY: it is given nothing to wait for besides messages.
    unsafe { MsgWaitForMultipleObjectsEx(None, left, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
}

/// Answers what came, or only has the thread begin to take messages.
fn pump(answers: bool) {
    let mut message = MSG::default();
    let take = if answers { PM_REMOVE } else { PM_NOREMOVE };
    // SAFETY: the message is a live local, and each is passed on as it came.
    unsafe {
        while PeekMessageW(&raw mut message, None, 0, 0, take).as_bool() && answers {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

#[cfg(test)]
mod tests;
