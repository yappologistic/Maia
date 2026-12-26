//! Looks at each thing before the system throws it away, and hears what became of it.
#![expect(
    clippy::inline_always,
    reason = "written out by the macro of the system's objects"
)]

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{E_ABORT, E_UNEXPECTED};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_SHARING_VIOLATION_SRC, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, IShellItem, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, PCWSTR, Ref, Result as Answer};
use windows_core::implement;

use super::super::{disk, wide};
use super::Thrown;
use crate::work::lock;

/// What the guard has seen.
#[derive(Default)]
pub(super) struct Seen {
    /// What was asked to go. The system goes through what is in it only to delete it.
    pub(super) asked: Vec<PathBuf>,
    /// Something would have been deleted for good.
    pub(super) refused: bool,
    /// What each thing became, by where it was.
    pub(super) gone: Vec<(PathBuf, Thrown)>,
    /// All that the system said, to be read by whoever wants to know what it does.
    #[cfg(test)]
    pub(super) said: Vec<String>,
}

/// Is asked by the system before each step, and told of it afterwards.
#[implement(IFileOperationProgressSink)]
pub(super) struct Guard(Arc<Mutex<Seen>>);

impl Guard {
    pub(super) fn new(seen: &Arc<Mutex<Seen>>) -> Self {
        Self(Arc::clone(seen))
    }
}

impl IFileOperationProgressSink_Impl for Guard_Impl {
    fn PreDeleteItem(&self, flags: u32, item: Ref<'_, IShellItem>) -> Answer<()> {
        let path = item.as_ref().and_then(place).unwrap_or_default();
        let mut seen = lock(&self.0);
        #[cfg(test)]
        seen.said
            .push(format!("before {flags:#x} {}", path.display()));
        let is_kept = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
        if is_kept && seen.asked.contains(&path) {
            return Ok(());
        }
        // The bin does not take this one: it would be gone. An error here ends everything. What
        // the bin has no room for the system does not tell.
        seen.refused = true;
        Err(E_ABORT.into())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<'_, IShellItem>,
        how: HRESULT,
        there: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        let mut seen = lock(&self.0);
        let path = item.as_ref().and_then(place).unwrap_or_default();
        let there = there.as_ref().and_then(place);
        #[cfg(test)]
        {
            let said = format!("after {:#x} {} {there:?}", how.0, path.display());
            seen.said.push(said);
        }
        if how == E_ABORT || seen.refused {
            return Ok(());
        }
        let what = match how.ok() {
            Ok(()) => there.ok_or_else(|| {
                io::Error::other("Windows did not say where it is now: look in the Recycle Bin")
            }),
            Err(error) => Err(told(&error)),
        };
        seen.gone.push((path, what));
        Ok(())
    }

    fn StartOperations(&self) -> Answer<()> {
        Ok(())
    }

    fn FinishOperations(&self, _: HRESULT) -> Answer<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Answer<()> {
        Err(E_UNEXPECTED.into())
    }

    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Answer<()> {
        Err(E_UNEXPECTED.into())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Answer<()> {
        Err(E_UNEXPECTED.into())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Answer<()> {
        Err(E_UNEXPECTED.into())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Answer<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> Answer<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> Answer<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> Answer<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> Answer<()> {
        Ok(())
    }
}

/// Where `item` is on the disk.
pub(super) fn place(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: the item is alive. The text is ours to give back, once, after it was read.
    unsafe {
        let text = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = disk::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.as_ptr().cast()));
        Some(path)
    }
}

/// What the shell says when something could not go.
fn told(error: &windows::core::Error) -> io::Error {
    match error.code() {
        COPYENGINE_E_SHARING_VIOLATION_SRC => io::Error::new(
            io::ErrorKind::ResourceBusy,
            "another program has it open, or something in it",
        ),
        COPYENGINE_E_ACCESS_DENIED_SRC => io::ErrorKind::PermissionDenied.into(),
        _ => wide::error(error),
    }
}
