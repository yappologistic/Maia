//! The place of a folder as Windows has it, a list of items from the desktop down.
//!
//! Windows has several places for some folders: the desktop and the downloads are in the folder of the
//! person, and each is a place of its own too. For Windows these are different folders, and a program
//! may ask for any of them. So a folder has an item for each.
//!
//! They are made and compared without a look at the disk. A folder may be on a computer that does not
//! answer, and neither Explorer, which keeps the list of windows, nor a caller may wait for that.
#![expect(
    clippy::inline_always,
    reason = "written out by the macro of the system's objects"
)]

use std::ffi::{OsString, c_void};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, CreateBindCtx,
};
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    FFFP_EXACTMATCH, GPFIDL_DEFAULT, IFileSystemBindData, IFileSystemBindData_Impl,
    IKnownFolderManager, ILCombine, ILGetSize, KF_FLAG_DONT_VERIFY, KnownFolderManager,
    SHGetPathFromIDListEx, SHParseDisplayName, STR_FILE_SYS_BIND_DATA, STR_PARSE_TRANSLATE_ALIASES,
};
use windows::core::{HSTRING, Result as Answer};
use windows_core::implement;

/// The longest path that Windows has, with its end.
const LONGEST: usize = 1 << 15;

/// A folder, at one of its places.
#[derive(Clone)]
pub(super) struct Item {
    pub(super) path: PathBuf,
    /// The list, with its end.
    list: Vec<u8>,
    /// The path as Windows writes it, which may be in other letters.
    written: PathBuf,
}

impl Item {
    /// All places of the folder at `path`, which is not looked for; none for one that Windows cannot
    /// name. The shell has to be ready on this thread.
    pub(super) fn all(path: &Path) -> Vec<Self> {
        let place = HSTRING::from(path.as_os_str());
        let mut items: Vec<Self> = Vec::new();
        // The one that a path is for programs, the one below the drive, and the one by its name.
        for made in [named(&place, true), named(&place, false), known(&place)] {
            // SAFETY: it was made just now and nothing else has it.
            let item = made.and_then(|made| unsafe { Self::take(path, made) });
            items.extend(
                item.ok()
                    .filter(|it| items.iter().all(|other| other.list != it.list)),
            );
        }
        items
    }

    /// The folder at `path` by an `item` that Windows made, which is freed.
    ///
    /// # Safety
    ///
    /// `item` is a whole list from the shell that nobody else frees.
    unsafe fn take(path: &Path, item: *mut ITEMIDLIST) -> Answer<Self> {
        // SAFETY: the item is whole, as the caller says. It is copied as long as Windows says it is.
        let (list, written) = unsafe {
            let length = ILGetSize(Some(item.cast_const())) as usize;
            let list = std::slice::from_raw_parts(item.cast::<u8>(), length).to_vec();
            let written = path_of(item);
            CoTaskMemFree(Some(item.cast()));
            (list, written)
        };
        Ok(Self {
            path: path.to_owned(),
            list,
            written: written.ok_or(E_INVALIDARG)?,
        })
    }

    /// The place as the list of windows takes it.
    pub(super) fn place(&self) -> Answer<VARIANT> {
        let length = u32::try_from(self.list.len()).map_err(|_| E_INVALIDARG)?;
        // SAFETY: the bytes live until the call is back, which copies them.
        unsafe { InitVariantFromBuffer(self.list.as_ptr().cast(), length) }
    }

    /// The path of `item`, which is directly in this folder and nowhere else.
    ///
    /// # Safety
    ///
    /// `item` is null or a whole list that lives until this is back.
    pub(super) unsafe fn path_in(&self, item: *const ITEMIDLIST) -> Answer<PathBuf> {
        if item.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: both lists are whole: this one was copied with its end, and the caller says so of
        // the other. What is made of them is freed once.
        let file = unsafe {
            let whole = ILCombine(Some(self.list.as_ptr().cast()), Some(item));
            let file = path_of(whole);
            CoTaskMemFree(Some(whole.cast()));
            file
        };
        let file = file.ok_or(E_INVALIDARG)?;
        let name: Option<OsString> = file.file_name().map(Into::into);
        match name {
            Some(name) if file.parent() == Some(Path::new(&self.written)) => {
                Ok(self.path.join(name))
            }
            _ => Err(E_INVALIDARG.into()),
        }
    }
}

/// The item of the folder at `place`, which Windows is told is there. When it `translates`, that is
/// the place that a path is for programs, and else the one below the drive.
fn named(place: &HSTRING, translates: bool) -> Answer<*mut ITEMIDLIST> {
    let mut item = null_mut();
    // SAFETY: the text and the context live until the calls are back.
    unsafe {
        let context = CreateBindCtx(0)?;
        let there: IFileSystemBindData = There.into();
        context.RegisterObjectParam(STR_FILE_SYS_BIND_DATA, &there)?;
        if translates {
            // That it is there is all that counts.
            context.RegisterObjectParam(STR_PARSE_TRANSLATE_ALIASES, &there)?;
        }
        SHParseDisplayName(place, &context, &raw mut item, 0, None)?;
    }
    Ok(item)
}

/// The item of `place` as one of the folders that Windows knows by a name, wherever those are now.
fn known(place: &HSTRING) -> Answer<*mut ITEMIDLIST> {
    // SAFETY: the text lives until the calls are back.
    unsafe {
        let folders: IKnownFolderManager =
            CoCreateInstance(&KnownFolderManager, None, CLSCTX_INPROC_SERVER)?;
        let folder = folders.FindFolderFromPath(place, FFFP_EXACTMATCH)?;
        folder.GetIDList(KF_FLAG_DONT_VERIFY.0 as u32)
    }
}

/// The path of an item from the desktop down, when it is one of files.
///
/// # Safety
///
/// `item` is null or a whole list that lives until this is back.
unsafe fn path_of(item: *const ITEMIDLIST) -> Option<PathBuf> {
    let mut path = vec![0_u16; LONGEST];
    // SAFETY: the caller says so of the item, and the room for the path is a live local.
    let is_known = !item.is_null()
        && unsafe { SHGetPathFromIDListEx(item, &mut path, GPFIDL_DEFAULT) }.as_bool();
    let end = path.iter().position(|&letter| letter == 0)?;
    let path = HSTRING::from_wide(path.get(..end)?).to_os_string();
    is_known.then(|| path.into())
}

/// Tells Windows what is at a path, so that it does not look there: a folder.
#[implement(IFileSystemBindData)]
struct There;

impl IFileSystemBindData_Impl for There_Impl {
    fn SetFindData(&self, _: *const WIN32_FIND_DATAW) -> Answer<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetFindData(&self, found: *mut WIN32_FIND_DATAW) -> Answer<()> {
        if found.cast::<c_void>().is_null() {
            return Err(E_POINTER.into());
        }
        let folder = WIN32_FIND_DATAW {
            dwFileAttributes: FILE_ATTRIBUTE_DIRECTORY.0,
            ..WIN32_FIND_DATAW::default()
        };
        // SAFETY: the caller gives room for it.
        unsafe { found.write(folder) };
        Ok(())
    }
}

#[cfg(test)]
mod tests;
