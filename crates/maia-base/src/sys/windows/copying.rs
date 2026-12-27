//! One file into another, by the system's own means: with its other streams and its marks, and
//! where the disk can, without writing the bytes a second time.

use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::mem::ManuallyDrop;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_REQUEST_ABORTED, HANDLE};
use windows::Win32::Storage::FileSystem::{
    COPY_FILE_COPY_SYMLINK, COPY_FILE_FAIL_IF_EXISTS, COPYPROGRESSROUTINE_PROGRESS, CopyFileExW,
    FILE_FLAG_NO_BUFFERING, LPPROGRESS_ROUTINE_CALLBACK_REASON, PROGRESS_CANCEL, PROGRESS_CONTINUE,
};

use super::folder::id_of;
use super::wide;
use crate::folder::Id;

/// Told how many bytes are there by now. An error ends the copy.
pub(super) type Step<'a> = dyn FnMut(u64) -> io::Result<()> + 'a;

/// What the system hands back at each step.
struct Run<'a, 'b> {
    step: &'a mut Step<'b>,
    /// The file that it made.
    made: Option<Id>,
    failed: Option<io::Error>,
}

/// Copies the file at `from` to `to`, where nothing may be. When that fails, gives the file that
/// was made by then with the error, should it still be there.
pub(super) fn copy(
    from: &Path,
    to: &Path,
    step: &mut Step<'_>,
) -> Result<(), (io::Error, Option<Id>)> {
    let bad = |error| (error, None);
    let whole = wide::whole(to).map_err(bad)?;
    let (from, to) = (wide::path(from).map_err(bad)?, wide::path(to).map_err(bad)?);
    let mut run = Run {
        step,
        made: None,
        failed: None,
    };
    let flags = COPY_FILE_FAIL_IF_EXISTS | COPY_FILE_COPY_SYMLINK;
    // SAFETY: both paths and `run` live through the call, and nothing else uses `run` meanwhile.
    // The system calls `on_step` on this thread, before it returns.
    let done = unsafe {
        CopyFileExW(
            wide::pointer(&from),
            wide::pointer(&to),
            Some(on_step),
            Some((&raw mut run).cast()),
            None,
            flags,
        )
    };
    done.map_err(|error| {
        let error = wide::error(&error);
        let ours = error.raw_os_error() == Some(ERROR_REQUEST_ABORTED.0 as i32);
        let error = run.failed.take().filter(|_| ours).unwrap_or(error);
        // Of a folder that has the name already the system says only that access is denied.
        let is_denied = run.made.is_none() && error.kind() == io::ErrorKind::PermissionDenied;
        if is_denied && fs::symlink_metadata(whole).is_ok_and(|there| there.is_dir()) {
            return (io::ErrorKind::AlreadyExists.into(), None);
        }
        (error, run.made)
    })
}

pub(crate) fn from_the_disk(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.custom_flags(FILE_FLAG_NO_BUFFERING.0);
    options.read(true).open(path)
}

/// # Safety
///
/// `run` has to lead to the [`Run`] of the copy that calls this, and nobody else may use that at
/// the time.
unsafe extern "system" fn on_step(
    _size: i64,
    _done: i64,
    _stream_size: i64,
    stream_done: i64,
    stream: u32,
    _why: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _from: HANDLE,
    to: HANDLE,
    run: *const c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    // SAFETY: as the caller promises.
    let run = unsafe { &mut *run.cast_mut().cast::<Run<'_, '_>>() };
    if run.made.is_none() {
        // SAFETY: the handle is open while this runs, and is only looked at: whoever opened it
        // closes it.
        let to = ManuallyDrop::new(unsafe { File::from_raw_handle(to.0) });
        run.made = id_of(&to).ok();
    }
    // The first stream is the file itself; the others are small and count for nothing.
    let done = if stream == 1 {
        u64::try_from(stream_done).unwrap_or(0)
    } else {
        return PROGRESS_CONTINUE;
    };
    match (run.step)(done) {
        Ok(()) => PROGRESS_CONTINUE,
        Err(error) => {
            run.failed = Some(error);
            PROGRESS_CANCEL
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;

    use crate::folder::{About, Folder};

    #[test]
    fn a_copy_has_the_streams_and_marks_and_one_broken_off_leaves_nothing() {
        let folder = std::env::temp_dir().join(format!("maia-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let from = folder.join("from.bin");
        fs::write(&from, vec![7; 5 << 20]).unwrap();
        let note = |name: &str| folder.join(format!("{name}:Zone.Identifier"));
        fs::write(note("from.bin"), "[ZoneTransfer]").unwrap();
        let mut rights = fs::metadata(&from).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&from, rights).unwrap();
        let (open, source) = (
            Folder::hold(&folder).unwrap(),
            fs::File::open(&from).unwrap(),
        );
        let name = OsStr::new("to.bin");
        let mut most = 0;
        open.copy_file(&source, name, &mut |done| {
            most = most.max(done);
            Ok(())
        })
        .unwrap();
        assert_eq!(most, 5 << 20);
        let about = About::of(&source).unwrap();
        open.finish_file(name, (&source, &about), true, true)
            .unwrap();
        let there = fs::metadata(folder.join(name)).unwrap();
        assert!(there.permissions().readonly());
        assert_eq!(there.modified().unwrap(), about.modified);
        assert_eq!(
            there.created().unwrap(),
            fs::metadata(&from).unwrap().created().unwrap()
        );
        assert_eq!(fs::read(note("to.bin")).unwrap(), b"[ZoneTransfer]");

        let taken = open.copy_file(&source, name, &mut |_| Ok(())).unwrap_err();
        assert_eq!(taken.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::metadata(folder.join(name)).unwrap().len(), 5 << 20);
        open.new_folder(OsStr::new("taken")).unwrap();
        let taken = open.copy_file(&source, OsStr::new("taken"), &mut |_| Ok(()));
        assert_eq!(taken.unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        let name = OsStr::new("half.bin");
        let ended = open.copy_file(&source, name, &mut |done| {
            if done > 0 {
                Err(std::io::Error::other("enough"))
            } else {
                Ok(())
            }
        });
        assert_eq!(ended.unwrap_err().to_string(), "enough");
        assert!(open.look(name).is_err());
        drop((open, source));
        for name in ["from.bin", "to.bin"] {
            let path = folder.join(name);
            let rights = fs::metadata(&path).unwrap().permissions();
            fs::set_permissions(path, super::super::disk::writable(&rights)).unwrap();
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
