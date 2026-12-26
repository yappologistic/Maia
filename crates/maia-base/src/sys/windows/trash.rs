//! The Recycle Bin, which only the system puts things in.
//!
//! The system deletes for good what its bin does not take, and asks no one when nobody can be
//! asked. So a [`Guard`] looks at each thing at the last moment and ends everything when that is
//! about to happen.

mod bins;
mod guard;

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
    FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
    IFileOperationProgressSink, IShellItem, SHCreateItemFromParsingName,
};
use windows::core::Result as Answer;

use super::folder::itself;
use super::wide;
use crate::folder::Id;
use crate::names::unfit;
use crate::work::lock;
pub use bins::folders;
use guard::{Guard, Seen, place};

/// Where something is in the bin, when the system says.
type Thrown = io::Result<Option<PathBuf>>;

/// Puts each of `paths` in the Recycle Bin of its disk, and says where in it that is. `None` when
/// the system did not tell. A link goes itself. What the bin does not take stays where it is. The
/// error is of kind `Unsupported` when its disk has no bin, or the person switched that off.
pub fn throw(paths: &[PathBuf]) -> Vec<Thrown> {
    // The system wants a thread of a kind that ours may not be.
    let done = thread::scope(|scope| scope.spawn(|| on_own_thread(paths)).join());
    done.unwrap_or_else(|_| failed(paths, &io::ErrorKind::Other.into()))
}

fn failed(paths: &[PathBuf], error: &io::Error) -> Vec<Thrown> {
    let one = |_| Err(io::Error::new(error.kind(), error.to_string()));
    paths.iter().map(one).collect()
}

fn on_own_thread(paths: &[PathBuf]) -> Vec<Thrown> {
    struct Joined;
    impl Drop for Joined {
        fn drop(&mut self) {
            // SAFETY: this thread was joined to it below, once, and all it got from it is gone.
            unsafe { CoUninitialize() };
        }
    }
    let kind = COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE;
    // SAFETY: the thread is new and ours, and leaves again when `_joined` goes.
    if let Err(error) = unsafe { CoInitializeEx(None, kind) }.ok() {
        return failed(paths, &wide::error(&error));
    }
    let _joined = Joined;
    let paths: Vec<PathBuf> = paths.iter().map(|path| wide::plain(path)).collect();
    let mut done: Vec<Option<Thrown>> = paths.iter().map(|_| None).collect();
    // All at once first, which is many times as quick. One that is refused ends that, and then
    // the others go one by one.
    let all: Vec<usize> = (0..paths.len()).collect();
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
    // SAFETY: all of it was made on this thread. While it runs the system calls the guard, here.
    let ended = unsafe { operation.PerformOperations() };
    let mut seen = lock(&seen);
    let is_one = asked.len() == 1;
    for (path, what) in std::mem::take(&mut seen.gone) {
        let is = |(_, asked): &&(usize, PathBuf)| is_one || *asked == path;
        if let Some(&(index, _)) = asked.iter().find(is) {
            set(done, index, what);
        }
    }
    let [(index, path)] = asked.as_slice() else {
        return;
    };
    if seen.refused {
        set(done, *index, Err(bins::refusal(path)));
    } else if let Err(error) = ended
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
fn item(path: &Path) -> io::Result<(IShellItem, PathBuf)> {
    let odd = || io::Error::other("the Recycle Bin can't take something with such a name");
    // The first two are the disk and its highest folder.
    if path.iter().skip(2).any(|name| unfit(name).is_some()) {
        return Err(odd());
    }
    // The guard would see it as well, and yet: nothing is to be gone.
    if bins::is_off_for(path) {
        return Err(bins::refusal(path));
    }
    let text = wide::text(path.as_os_str())?;
    // SAFETY: the text lives through the call.
    let item = unsafe { SHCreateItemFromParsingName(wide::pointer(&text), None) };
    let item: IShellItem = item.map_err(|error| {
        if text.len() >= MAX_PATH as usize && std::fs::symlink_metadata(path).is_ok() {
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("maia-bin-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder).unwrap();
        crate::paths::real(&folder).unwrap()
    }

    #[test]
    fn a_name_that_the_shell_reads_as_another_is_refused() {
        let folder = folder("odd");
        let other = folder.join("notes");
        fs::write(&other, "other").unwrap();
        for name in ["notes.", "notes ", "notes. ."] {
            let path = folder.join(name);
            fs::write(wide::whole(&path).unwrap(), "odd").unwrap();
            let refused = item(&path).unwrap_err().to_string();
            assert!(refused.contains("such a name"), "{refused}");
        }
        assert_eq!(fs::read(&other).unwrap(), b"other");
        fs::remove_dir_all(wide::whole(&folder).unwrap()).unwrap();
    }

    /// With the bin of this very computer, so only where that is thrown away afterwards.
    #[test]
    fn the_real_bin_takes_things_and_says_where() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let folder = folder("real");
        let paths: Vec<PathBuf> = (0..5).map(|n| folder.join(format!("{n}.txt"))).collect();
        for path in &paths {
            fs::write(path, path.to_string_lossy().as_bytes()).unwrap();
        }
        let mut asked = paths.clone();
        asked.insert(2, folder.join("not there"));
        let mut done = throw(&asked);
        assert!(done.remove(2).is_err());
        let bins = folders();
        for (path, there) in paths.iter().zip(done) {
            let there = there.unwrap().unwrap();
            assert!(!path.exists(), "{}", path.display());
            assert_eq!(fs::read(&there).unwrap(), path.to_string_lossy().as_bytes());
            assert!(bins.iter().any(|bin| there.starts_with(bin)), "{bins:?}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    /// What is reached over the network has no bin, and this computer can be reached so too.
    #[test]
    fn what_no_bin_takes_stays() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let folder = folder("refused");
        let here = folder.join("precious.txt");
        fs::write(&here, "precious").unwrap();
        let (drive, rest) = here.to_str().unwrap().split_once(r":\").unwrap();
        let there = PathBuf::from(format!(r"\\localhost\{drive}$\{rest}"));
        if !there.exists() {
            eprintln!("this computer shares nothing with itself: skipped");
            return;
        }
        let refused = throw(&[there, folder.join("not there")]);
        let kinds: Vec<_> = refused
            .iter()
            .map(|one| one.as_ref().unwrap_err().kind())
            .collect();
        assert_eq!(kinds, [io::ErrorKind::Unsupported, io::ErrorKind::NotFound]);
        assert_eq!(fs::read(&here).unwrap(), b"precious");
        fs::remove_dir_all(folder).unwrap();
    }
}
