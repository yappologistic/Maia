//! The Recycle Bin, which only the system puts things in.
//!
//! The system deletes for good what its bin does not take, and asks no one when nobody can be
//! asked. Three things stand before that: what the bin has no [`Room`] for never gets there, a
//! [`Guard`] ends everything when the system says at the last moment that it will delete, and a
//! [`Net`] holds a file that it deleted nevertheless.

mod bins;
mod guard;
mod net;
mod room;
#[cfg(test)]
mod tests;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FileOperation,
    IFileOperation, IFileOperationProgressSink, IShellItem, SHCreateItemFromParsingName,
};
use windows::core::Result as Answer;

use super::folder::itself;
use super::wide;
use crate::folder::Id;
use crate::names::unfit;
use crate::work::lock;
pub use bins::folders;
use guard::{Guard, Seen, place};
use net::Net;
use room::Room;

/// Where something is in the bin.
type Thrown = io::Result<PathBuf>;

/// Puts each of `paths` in the Recycle Bin of its disk, and says where in it that is. A link goes
/// itself. What the bin does not take stays where it is. The error is of kind `Unsupported` when its disk has no bin, or the person switched that off.
pub fn throw(paths: &[PathBuf]) -> Vec<Thrown> {
    // The system wants a thread of a kind that ours may not be.
    on_own_thread(|| throw_from_here(paths)).unwrap_or_else(|error| failed(paths, &error))
}

fn failed(paths: &[PathBuf], error: &io::Error) -> Vec<Thrown> {
    let one = |_| Err(io::Error::new(error.kind(), error.to_string()));
    paths.iter().map(one).collect()
}

/// Does `work` where the objects of the system can be used.
fn on_own_thread<T: Send>(work: impl FnOnce() -> T + Send) -> io::Result<T> {
    struct Joined;
    impl Drop for Joined {
        fn drop(&mut self) {
            // SAFETY: this thread was joined to it below, once, and all it got from it is gone.
            unsafe { CoUninitialize() };
        }
    }
    let kind = COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE;
    let joined = || {
        // SAFETY: the thread is new and ours, and leaves again when `_joined` goes.
        let joined = unsafe { CoInitializeEx(None, kind) }.ok();
        joined.map_err(|error| wide::error(&error))?;
        let _joined = Joined;
        Ok(work())
    };
    let done = thread::scope(|scope| scope.spawn(joined).join());
    done.unwrap_or_else(|_| Err(io::ErrorKind::Other.into()))
}

fn throw_from_here(paths: &[PathBuf]) -> Vec<Thrown> {
    let paths: Vec<PathBuf> = paths.iter().map(|path| wide::plain(path)).collect();
    let mut done: Vec<Option<Thrown>> = paths.iter().map(|_| None).collect();
    let mut room = Room::default();
    let mut all = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        match bins::is_in_use(path).and_then(|()| room.take(path)) {
            Ok(()) => all.push(index),
            Err(error) => set(&mut done, index, Err(error)),
        }
    }
    // All at once first, which is many times as quick. One that is refused ends that, and then
    // the others go one by one.
    run(&paths, &all, &mut done);
    for index in all {
        if done.get(index).is_some_and(Option::is_none) {
            run(&paths, &[index], &mut done);
        }
    }
    let unknown = || Err(io::Error::other("the Recycle Bin did not take it"));
    done.into_iter()
        .map(|one| one.unwrap_or_else(unknown))
        .collect()
}

/// Throws those `which` away together, and writes down what became of each, as far as that is
/// known.
fn run(paths: &[PathBuf], which: &[usize], done: &mut [Option<Thrown>]) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let started = start(&seen, HOW);
    let operation = match &started {
        Ok(operation) => operation,
        Err(error) => {
            for &index in which {
                set(done, index, Err(wide::error(error)));
            }
            return;
        }
    };
    let mut asked = Vec::new();
    for &index in which {
        let Some(path) = paths.get(index) else {
            continue;
        };
        // SAFETY: the item is alive, and no sink of its own is given.
        let added = item(path).and_then(|(item, there)| {
            unsafe { operation.DeleteItem(&item, None::<&IFileOperationProgressSink>) }
                .map_err(|error| wide::error(&error))?;
            Ok(there)
        });
        match added {
            Ok(there) => asked.push((index, there)),
            Err(error) => set(done, index, Err(error)),
        }
    }
    if asked.is_empty() {
        return;
    }
    lock(&seen).asked = asked.iter().map(|(_, path)| path.clone()).collect();
    let nets: Vec<_> = asked.iter().map(|(_, path)| Net::below(path)).collect();
    // SAFETY: all of it was made on this thread. While it runs the system calls the guard, here.
    let ended = unsafe { operation.PerformOperations() };
    note(&asked, &mut lock(&seen), ended.err(), done);
    for ((index, path), net) in asked.iter().zip(nets) {
        if let Some(net) = net {
            settle(path, net, *index, done);
        }
    }
}

/// Writes down what the guard saw become of each that was `asked` to go, and what the whole
/// `failed` with.
fn note(
    asked: &[(usize, PathBuf)],
    seen: &mut Seen,
    failed: Option<windows::core::Error>,
    done: &mut [Option<Thrown>],
) {
    let is_one = asked.len() == 1;
    for (path, what) in std::mem::take(&mut seen.gone) {
        let is = |(_, asked): &&(usize, PathBuf)| is_one || *asked == path;
        if let Some(&(index, _)) = asked.iter().find(is) {
            set(done, index, what);
        }
    }
    let [(index, _)] = asked else {
        return;
    };
    if seen.refused {
        let text = "Windows would have deleted it for good instead of keeping it";
        set(done, *index, Err(io::Error::other(text)));
    } else if let Some(error) = failed
        && done.get(*index).is_some_and(Option::is_none)
    {
        set(done, *index, Err(wide::error(&error)));
    }
}

/// Takes the net away when what was at `path` is still there or in the bin, or else brings it back.
fn settle(path: &Path, net: Net, index: usize, done: &mut [Option<Thrown>]) {
    let there = done.get(index).and_then(Option::as_ref);
    let there = there.and_then(|there| there.as_ref().ok());
    let is_there = |path: &Path| wide::whole(path).and_then(fs::symlink_metadata).is_ok();
    if there.is_some_and(|there| is_there(there)) || is_there(path) {
        return net.take_away();
    }
    let brought = net.bring_back();
    let text = match brought {
        Ok(()) => "Windows deleted it instead of keeping it, so it was brought back".to_owned(),
        Err(error) => format!(
            "Windows deleted it instead of keeping it. It is beside where it was, as “.….maia-kept” \
             ({error})"
        ),
    };
    set(done, index, Err(io::Error::other(text)));
}

fn set(done: &mut [Option<Thrown>], index: usize, what: Thrown) {
    if let Some(one) = done.get_mut(index) {
        *one = Some(what);
    }
}

/// Into the bin, and with no word to the person.
const HOW: FILEOPERATION_FLAGS =
    FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 | FOF_NO_UI.0 | FOFX_RECYCLEONDELETE.0);

/// An operation that has a guard.
fn start(seen: &Arc<Mutex<Seen>>, how: FILEOPERATION_FLAGS) -> Answer<IFileOperation> {
    let guard: IFileOperationProgressSink = Guard::new(seen).into();
    // SAFETY: this thread was joined to the system's objects, and only it uses these.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(how)?;
        operation.Advise(&guard)?;
        Ok(operation)
    }
}

/// What is at `path`, for the shell, and where that has it. It reads some paths as those of other
/// files, so such a one is refused.
fn item(path: &Path) -> io::Result<(IShellItem, PathBuf)> {
    let odd = || io::Error::other("the Recycle Bin can't take something with such a name");
    // The first two are the disk and its highest folder.
    if path.iter().skip(2).any(|name| unfit(name).is_some()) {
        return Err(odd());
    }
    let text = wide::text(path.as_os_str())?;
    // SAFETY: the text lives through the call.
    let item = unsafe { SHCreateItemFromParsingName(wide::pointer(&text), None) };
    let item: IShellItem = item.map_err(|error| {
        if text.len() >= MAX_PATH as usize && fs::symlink_metadata(path).is_ok() {
            return io::Error::other("its path is too long for the Recycle Bin");
        }
        wide::error(&error)
    })?;
    let there = place(&item).ok_or_else(odd)?;
    // Old names of eight letters are written out in full.
    let id = |path: &Path| itself(path, FILE_READ_ATTRIBUTES.0).and_then(|file| Id::of(&file));
    if there == path || id(&there)? == id(path)? {
        Ok((item, there))
    } else {
        Err(odd())
    }
}
