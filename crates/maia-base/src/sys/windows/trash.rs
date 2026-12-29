//! The Recycle Bin, which only the system puts things in.
//!
//! The system deletes for good what its bin does not take, and asks no one when nobody can be
//! asked. Two things stand before that for whatever is thrown away, as seen on Windows Server 2025
//! (10.0.26100) with things too large for the bin:
//!
//! - Nothing goes there that the bin has no [`room`] for.
//! - A file was gone in spite of that promise of the system, with success and no word before, so
//!   a [`Net`] holds it. A folder has none, but the system goes through one to delete it and says so
//!   of the first thing in it, and there the [`Guard`] ends everything. It does so for a file as well
//!   where the bin is turned off.
//!
//! The system can be told to warn first, but then waits for an answer that nobody gives.

mod bins;
mod guard;
mod list;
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
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FOLDERID_RecycleBinFolder, FileOperation,
    IFileOperation, IFileOperationProgressSink, IShellItem, SHCNE_UPDATEDIR, SHCNF_FLUSHNOWAIT,
    SHCNF_IDLIST, SHChangeNotify, SHCreateItemFromParsingName, SHGetKnownFolderIDList,
};
use windows::core::Result as Answer;

use super::folder::itself;
use super::{watch, wide};
use crate::folder::Id;
use crate::names::unfit;
use crate::work::lock;
pub use bins::folders;
pub(super) use guard::place;
use guard::{Guard, Seen};
use list::List;
use net::Net;

/// What stands for the bins of all disks together, as the shell writes it.
pub const FRONT: &str = "shell:RecycleBinFolder";

/// Where something is in the bin.
type Thrown = io::Result<PathBuf>;

/// Puts each of `paths` in the Recycle Bin of its disk, and says where in it that is. A link goes
/// itself. What the bin does not take stays where it is. The error is of kind `Unsupported` when its
/// disk has no bin, or the person switched that off.
pub fn throw(paths: &[PathBuf]) -> Vec<Thrown> {
    // The system wants a thread of a kind that ours may not be.
    on_own_thread(|| throw_from_here(paths)).unwrap_or_else(|error| failed(paths, &error))
}

/// Whether the disk of `path` has no bin, or the person switched that off.
pub fn is_missing(path: &Path) -> bool {
    bins::is_in_use(&wide::plain(path))
        .is_err_and(|error| error.kind() == io::ErrorKind::Unsupported)
}

/// Whether `path`, as the bin at `bin` has it, was on the disk of that bin. The path is not looked for.
pub fn is_of(bin: &Path, path: &Path) -> bool {
    bins::is_beside(bin, path)
}

/// Has Windows look at its bin again: things have left it that it did not take out itself.
/// Without that its icon goes on saying that something is in there.
pub fn tell() {
    let told = on_own_thread(|| {
        // SAFETY: the list is ours to give back, once, after the call that reads it.
        unsafe {
            if let Ok(bin) = SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) {
                let flags = SHCNF_IDLIST | SHCNF_FLUSHNOWAIT;
                SHChangeNotify(SHCNE_UPDATEDIR, flags, Some(bin.cast_const().cast()), None);
                CoTaskMemFree(Some(bin.cast_const().cast()));
            }
        }
    });
    // It finds out later by itself.
    drop(told);
}

fn failed(paths: &[PathBuf], error: &io::Error) -> Vec<Thrown> {
    let one = |_| Err(io::Error::new(error.kind(), error.to_string()));
    paths.iter().map(one).collect()
}

/// Does `work` where the objects of the system can be used.
pub(super) fn on_own_thread<T: Send>(work: impl FnOnce() -> T + Send) -> io::Result<T> {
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
    thread::scope(|scope| {
        let own = thread::Builder::new().spawn_scoped(scope, joined)?;
        let done = own.join();
        done.unwrap_or_else(|_| Err(io::ErrorKind::Other.into()))
    })
}

fn throw_from_here(paths: &[PathBuf]) -> Vec<Thrown> {
    let paths: Vec<PathBuf> = paths.iter().map(|path| wide::plain(path)).collect();
    let mut done: Vec<Option<Thrown>> = paths.iter().map(|_| None).collect();
    let mut all = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        match bins::is_in_use(path).and_then(|()| room::check(path)) {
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
    let started = start(&seen);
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
    // Without a list one could only stay behind, and nothing is lost by that.
    let _list = List::of(asked.iter().map(|(_, path)| path.as_path()));
    let _aside: Vec<_> = asked.iter().map(|(_, path)| watch::aside(path)).collect();
    let nets: Vec<_> = asked.iter().map(|(_, path)| Net::below(path)).collect();
    // SAFETY: all of it was made on this thread. While it runs the system calls the guard, here.
    let ended = unsafe { operation.PerformOperations() };
    note(&asked, &mut lock(&seen), ended.err(), done);
    for ((index, _), net) in asked.iter().zip(nets) {
        let there = done.get(*index).and_then(Option::as_ref);
        let there = there.and_then(|there| there.as_deref().ok());
        if let Some(Err(error)) = net.map(|net| net.settle(there)) {
            set(done, *index, Err(error));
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

fn set(done: &mut [Option<Thrown>], index: usize, what: Thrown) {
    if let Some(one) = done.get_mut(index) {
        *one = Some(what);
    }
}

/// An operation that has a guard and shows nothing.
fn start(seen: &Arc<Mutex<Seen>>) -> Answer<IFileOperation> {
    let guard: IFileOperationProgressSink = Guard::new(seen).into();
    // SAFETY: this thread was joined to the system's objects, and only it uses these.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        operation.SetOperationFlags(FOF_ALLOWUNDO | FOF_NO_UI | FOFX_RECYCLEONDELETE)?;
        operation.Advise(&guard)?;
        Ok(operation)
    }
}

/// What is at `path`, for the shell, and where that has it. It reads some paths as those of other
/// files, so such a one is refused.
pub(super) fn item(path: &Path) -> io::Result<(IShellItem, PathBuf)> {
    let odd = || io::Error::other("Windows can't do this with something that has such a name");
    // The first two are the disk and its highest folder.
    if path.iter().skip(2).any(|name| unfit(name).is_some()) {
        return Err(odd());
    }
    let text = wide::text(path.as_os_str())?;
    // SAFETY: the text lives through the call.
    let item = unsafe { SHCreateItemFromParsingName(wide::pointer(&text), None) };
    let item: IShellItem = item.map_err(|error| {
        if text.len() >= MAX_PATH as usize && fs::symlink_metadata(path).is_ok() {
            return io::Error::other("its path is too long for Windows to do this");
        }
        wide::error(&error)
    })?;
    let there = place(&item).ok_or_else(odd)?;
    // Old names of eight letters are written out in full.
    if there == path || id_at(&there)? == id_at(path)? {
        Ok((item, there))
    } else {
        Err(odd())
    }
}

/// Which file or folder is at `path`, a link itself.
fn id_at(path: &Path) -> io::Result<Id> {
    itself(&wide::whole(path)?, FILE_READ_ATTRIBUTES.0).and_then(|file| Id::of(&file))
}
